use std::hint::black_box;
use std::sync::Barrier;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::cardzones::bench_support::{
    BenchLayer, BenchSpareBounded, BenchSpareUnbounded, make_bench_layer,
};
use crate::copyback::readbacks::bench_title_hash;
use crate::texevents::burst_bench_support::{BenchObjects, bench_read_cap, bench_with_runs};

#[derive(Clone, Copy)]
struct MemSample {
    private_bytes: u64,
    working_set_bytes: u64,
}

fn sample_process_mem() -> MemSample {
    let mut pmc: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut pmc).cast(), pmc.cb) };
    assert_ne!(ok, 0, "K32GetProcessMemoryInfo failed");
    MemSample {
        private_bytes: pmc.PrivateUsage as u64,
        working_set_bytes: pmc.WorkingSetSize as u64,
    }
}

fn delta_mib(after: u64, before: u64) -> f64 {
    (after as f64 - before as f64) / (1024.0 * 1024.0)
}

fn percentile_f64(sorted: &[f64], p: usize) -> f64 {
    let idx = ((sorted.len() - 1) * p) / 100;
    sorted[idx]
}

struct BurstResult {
    peak_priv_mib: f64,
    peak_ws_mib: f64,
    retained_priv_mib: f64,
    retained_ws_mib: f64,
    elapsed_ms: f64,
    spare_layers: usize,
    spare_bytes: usize,
    read_cap_total: usize,
    objects_filled: usize,
    objects_video_sets: usize,
}

fn run_burst_cycle(bounded: bool, src_rb: &[u8], src_tex: &[u8]) -> BurstResult {
    const WORKERS: usize = 4;
    const LAYERS: usize = 48;
    const LAYER_MARK_BYTES: usize = 1024 * 1024;
    const OBJECTS_TOTAL: usize = 4096;
    const OBJECTS_RELEASE: usize = 4000;

    let before = sample_process_mem();
    let started = Instant::now();

    let peak_barrier = Barrier::new(WORKERS + 1);
    let release_barrier = Barrier::new(WORKERS + 1);
    let steady_barrier = Barrier::new(WORKERS + 1);
    let exit_barrier = Barrier::new(WORKERS + 1);
    let read_cap_sum = AtomicUsize::new(0);

    let (spare_layers, spare_bytes, objects_filled, objects_video_sets, peak, retained) =
        std::thread::scope(|s| {
            for _ in 0..WORKERS {
                s.spawn(|| {
                    // Burst 1: oversized readback title_hash SCRATCH (8 MiB per thread).
                    let h0 = bench_title_hash(src_rb, bounded);
                    black_box(h0);

                    // Burst 2: oversized texevents READ scratch (16 MiB per thread), holding peak
                    // at the barrier so all worker READ buffers overlap simultaneously.
                    let h1 = bench_with_runs(src_tex, bounded, |bytes| {
                        let hash = *blake3::hash(bytes).as_bytes();
                        peak_barrier.wait();
                        release_barrier.wait();
                        hash
                    });
                    black_box(h1);

                    // Post-burst steady state: 4 smaller frames within caps.
                    let rb_small = &src_rb[..256 * 1024];
                    let tex_small = &src_tex[..512 * 1024];
                    for _ in 0..4 {
                        black_box(bench_title_hash(rb_small, bounded));
                        black_box(bench_with_runs(tex_small, bounded, |bytes| {
                            *blake3::hash(bytes).as_bytes()
                        }));
                    }

                    read_cap_sum.fetch_add(bench_read_cap(bounded), Ordering::Relaxed);
                    steady_barrier.wait();
                    exit_barrier.wait();
                });
            }

            // Main thread builds burst CardZones layers + texevents Objects tracking.
            let layers: Vec<BenchLayer> = (0..LAYERS)
                .map(|_| make_bench_layer(LAYER_MARK_BYTES))
                .collect();
            let mut objects = BenchObjects::new(bounded);
            objects.populate_and_release(OBJECTS_TOTAL, 0);

            peak_barrier.wait();
            let peak = sample_process_mem();
            release_barrier.wait();

            let mut spare_bounded = BenchSpareBounded::new();
            let mut spare_unbounded = BenchSpareUnbounded::new();
            let (spare_layers, spare_bytes) = if bounded {
                spare_bounded.return_layers(layers);
                objects.populate_and_release(0, OBJECTS_RELEASE);
                spare_bounded.stats()
            } else {
                spare_unbounded.return_layers(layers);
                spare_unbounded.stats()
            };
            let (objects_filled, objects_video_sets) = objects.counts();

            steady_barrier.wait();
            let retained = sample_process_mem();
            exit_barrier.wait();

            (
                spare_layers,
                spare_bytes,
                objects_filled,
                objects_video_sets,
                peak,
                retained,
            )
        });

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let read_cap_total = read_cap_sum.load(Ordering::Relaxed);

    BurstResult {
        peak_priv_mib: delta_mib(peak.private_bytes, before.private_bytes),
        peak_ws_mib: delta_mib(peak.working_set_bytes, before.working_set_bytes),
        retained_priv_mib: delta_mib(retained.private_bytes, before.private_bytes),
        retained_ws_mib: delta_mib(retained.working_set_bytes, before.working_set_bytes),
        elapsed_ms,
        spare_layers,
        spare_bytes,
        read_cap_total,
        objects_filled,
        objects_video_sets,
    }
}

#[test]
#[ignore = "isolated synthetic burst A/B benchmark; run in --release -- --ignored --nocapture"]
fn bench_synthetic_burst_ab_isolated() {
    let mut src_rb = vec![0x5Au8; 8 * 1024 * 1024];
    let mut src_tex = vec![0xA5u8; 16 * 1024 * 1024];
    for i in (0..src_rb.len()).step_by(4096) {
        src_rb[i] = (i >> 12) as u8;
    }
    for i in (0..src_tex.len()).step_by(4096) {
        src_tex[i] = (i >> 12) as u8;
    }

    // Warm up allocator/thread/blake3 paths.
    let _ = run_burst_cycle(true, &src_rb, &src_tex);
    let _ = run_burst_cycle(false, &src_rb, &src_tex);

    const ROUNDS: usize = 101;
    let mut base_results = Vec::with_capacity(ROUNDS);
    let mut head_results = Vec::with_capacity(ROUNDS);

    for r in 0..ROUNDS {
        if r % 2 == 0 {
            base_results.push(run_burst_cycle(false, &src_rb, &src_tex));
            head_results.push(run_burst_cycle(true, &src_rb, &src_tex));
        } else {
            head_results.push(run_burst_cycle(true, &src_rb, &src_tex));
            base_results.push(run_burst_cycle(false, &src_rb, &src_tex));
        }
    }

    let summarize = |label: &str, items: &[BurstResult]| {
        let mut peak_priv: Vec<f64> = items.iter().map(|x| x.peak_priv_mib).collect();
        let mut peak_ws: Vec<f64> = items.iter().map(|x| x.peak_ws_mib).collect();
        let mut ret_priv: Vec<f64> = items.iter().map(|x| x.retained_priv_mib).collect();
        let mut ret_ws: Vec<f64> = items.iter().map(|x| x.retained_ws_mib).collect();
        let mut ms: Vec<f64> = items.iter().map(|x| x.elapsed_ms).collect();
        for v in [
            &mut peak_priv,
            &mut peak_ws,
            &mut ret_priv,
            &mut ret_ws,
            &mut ms,
        ] {
            v.sort_by(f64::total_cmp);
        }
        let last = items.last().unwrap();
        println!(
            "{label}: peak_priv_p50={:.2} MiB peak_ws_p50={:.2} MiB | retained_priv_p50={:.2} MiB retained_ws_p50={:.2} MiB | burst_ms p50={:.2} p95={:.2} p99={:.2} | spare_layers={} spare_mib={:.2} read_cap_mib={:.2} obj_filled={} obj_video_sets={}",
            percentile_f64(&peak_priv, 50),
            percentile_f64(&peak_ws, 50),
            percentile_f64(&ret_priv, 50),
            percentile_f64(&ret_ws, 50),
            percentile_f64(&ms, 50),
            percentile_f64(&ms, 95),
            percentile_f64(&ms, 99),
            last.spare_layers,
            last.spare_bytes as f64 / (1024.0 * 1024.0),
            last.read_cap_total as f64 / (1024.0 * 1024.0),
            last.objects_filled,
            last.objects_video_sets,
        );
    };

    summarize("base_unbounded", &base_results);
    summarize("head_bounded", &head_results);
}
