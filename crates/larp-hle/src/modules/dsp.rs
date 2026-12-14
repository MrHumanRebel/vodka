//! The console's audio DSP (`chad.dll`): streams that convolve blocks of
//! float samples with an impulse response (reverb), or run other block
//! transforms, on a coprocessor.
//!
//! A title connects once with a memory block for the DSP, activates
//! streams, and submits one command per block (gains, an input and an
//! output buffer). Activation hands back a status block whose second word is
//! the ticket of the last completed command and whose fourth is its result;
//! the title checks it one block later and treats a late command as an
//! overrun. Supported convolutions run on dedicated workers by default.
//!
//! Mono convolutions of 1024-frame blocks are computed on the CPU ([`conv`]):
//! the only streams the title activates (one wet-only convolution on each
//! channel of its two reverb submixes; four 256-frame mixer blocks make one
//! command, gains 1 and 1). The impulse response is
//! the title's wave asset as stored, in the coprocessor's own layout:
//! 2048-float partitions of interleaved complex bins (a last partition
//! starting with the word 0xFFFFACE1 is a marker, not response), convolved
//! with a ring of the input blocks' spectra. The title's code computes no
//! transform, so the layout is read off the assets, not off the code.
// shortcut: stereo and 512-frame convolutions, and the other block
// transforms, are not computed (the title activates none); their outputs
// are zeros.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use super::apu::workers::{Pool, Workers};
use super::xasync::E_INVALIDARG;
use super::xgameruntime::{HRESULT, S_OK};
use crate::{HleModule, hle_export};

const E_FAIL: HRESULT = 0x8000_4005_u32 as i32;
const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;

const CONVOLUTION: u32 = 1;
/// Option bits that need a stereo stream, and one convolution refuses.
const STEREO_OPTIONS: u32 = 2 | 8;
const NOT_FOR_CONVOLUTION: u32 = 4;

pub struct Dsp {
    max_streams: u32,
    active: Mutex<u32>,
}

/// What activation describes.
#[repr(C, packed)]
pub struct StreamDesc {
    kind: u32,
    options: u32,
    frames: u32,
    channels: u32,
    ir_floats: u32,
    ir: *const f32,
}

/// The status block a stream's owner polls.
#[repr(C)]
pub struct Status {
    submitted: u32,
    completed: u32,
    reserved: u32,
    result: HRESULT,
}

pub struct Stream {
    dsp: *mut Dsp,
    frames: u32,
    channels: u32,
    status: Box<UnsafeCell<Status>>,
    id: u32,
    asynchronous: bool,
    blocks: Blocks,
    /// A mono convolution of 1024-frame blocks, computed here ([`conv`]);
    /// `None` for every other stream, whose output is silence.
    conv: Mutex<Option<conv::Convolver>>,
}

const MAX_IN_FLIGHT: u32 = 2;
static LATE: AtomicU64 = AtomicU64::new(0);
static FULL: AtomicU64 = AtomicU64::new(0);

/// The mixer must let the worker run when both slots are occupied. Share
/// the buffer pool's lock so checking capacity and parking cannot miss a
/// completion. The worker never holds this lock while convolving.
#[derive(Default)]
struct Blocks {
    state: Mutex<BlockState>,
    completed: Condvar,
}

#[derive(Default)]
struct BlockState {
    in_flight: u32,
    waiters: u32,
    spare: Option<Vec<f32>>,
}

impl Blocks {
    fn reserve(&self, copy: bool, ticket: u32) -> Option<Vec<f32>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let full = state.in_flight >= MAX_IN_FLIGHT;
        if full {
            state.waiters += 1;
            state = self
                .completed
                .wait_while(state, |s| s.in_flight >= MAX_IN_FLIGHT)
                .unwrap_or_else(|e| e.into_inner());
            state.waiters -= 1;
        }
        let late = state.in_flight != 0;
        state.in_flight += 1;
        let input = copy.then(|| state.spare.take().unwrap_or_default());
        drop(state);
        if full && FULL.fetch_add(1, Ordering::Relaxed) == 0 {
            tracing::warn!(
                "audio DSP: a block waited for room, {MAX_IN_FLIGHT} of its stream's blocks still in flight (said once)"
            );
        }
        if late && LATE.fetch_add(1, Ordering::Relaxed) < 5 {
            tracing::debug!(
                ticket,
                "audio DSP: block reserved while previous block still running"
            );
        }
        input
    }

    /// Last access to the stream. Notify under the lock so teardown cannot
    /// free the condition variable before this worker has finished using it.
    fn complete(&self, input: Option<Vec<f32>>) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.spare.is_none() {
            state.spare = input;
        }
        state.in_flight -= 1;
        if state.waiters != 0 {
            self.completed.notify_all();
        }
    }

    fn drain(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.in_flight == 0 {
            return;
        }
        state.waiters += 1;
        let (mut state, timeout) = self
            .completed
            .wait_timeout_while(state, Duration::from_secs(5), |s| s.in_flight != 0)
            .unwrap_or_else(|e| e.into_inner());
        if timeout.timed_out() {
            let left = state.in_flight;
            drop(state);
            tracing::error!(
                left,
                "audio DSP: deactivate still waiting after 5 s for worker threads to drain"
            );
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state = self
                .completed
                .wait_while(guard, |s| s.in_flight != 0)
                .unwrap_or_else(|e| e.into_inner());
        }
        state.waiters -= 1;
    }
}

fn asynchronous() -> bool {
    super::apu::asynchronous()
}

pub(crate) fn wait_until_none(count: &AtomicU32, what: &str) {
    let since = std::time::Instant::now();
    let mut said = false;
    while count.load(Ordering::Acquire) != 0 {
        if !said && since.elapsed() > std::time::Duration::from_secs(5) {
            said = true;
            tracing::error!(what, left = count.load(Ordering::Relaxed), "audio: still waiting after 5 s for worker threads to drain");
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

struct Job {
    stream: *const Stream,
    input: Option<Vec<f32>>,
    title_input: *const f32,
    gains: [f32; 2],
    output: *mut f32,
    ticket: u32,
}

// SAFETY: stream outlives its blocks (deactivation drains `in_flight`), and
// `output` is the title's buffer for this block.
unsafe impl Send for Job {}

fn workers() -> &'static Workers<Job> {
    static WORKERS: OnceLock<Workers<Job>> = OnceLock::new();
    WORKERS.get_or_init(|| Workers::new(Pool::Dsp, run))
}

/// CPU convolution of mono 1024-frame blocks with a partitioned
/// frequency-domain impulse response.
pub mod conv {
    use std::sync::OnceLock;

    /// Frames in one block.
    pub const BLOCK: usize = 1024;
    /// The transform's size, and the floats in one impulse response
    /// partition (bins 0..1024, interleaved re/im).
    const N: usize = 2 * BLOCK;
    /// The first word of a trailing partition that is not response.
    const MARKER: u32 = 0xFFFF_ACE1;

    const IFFT_SCALE: f32 = 2.0 / N as f32;

    // The 2048-point real transform runs as a 1024-point complex one over
    // packed even/odd samples (`z[n] = x[2n] + i x[2n+1]`), then an R2C
    // unpack to bins 0..1024; the inverse packs (C2R) and runs the same
    // 1024-point transform. Bin 1024 (Nyquist) is dropped as before.
    /// Points of the complex transform.
    const CFFT: usize = BLOCK;
    const CFFT_HALF: usize = CFFT / 2;
    const CFFT_LOG2: u32 = CFFT.trailing_zeros();
    const SWAP_PAIR_COUNT: usize = (CFFT - (1 << (CFFT_LOG2 / 2))) / 2;
    const _: () = assert!(N.is_power_of_two() && CFFT >= 8 && N / 2 == CFFT);

    struct FftPlan {
        /// 9-bit reversal, for packing the zero-padded input (whose first
        /// stage is a copy).
        bit_rev_9: [u16; CFFT_HALF],
        swap_pairs: [(u16, u16); SWAP_PAIR_COUNT],
        fwd_re: [f32; CFFT],
        fwd_im: [f32; CFFT],
        inv_re: [f32; CFFT],
        inv_im: [f32; CFFT],
        r2c_re: [f32; CFFT_HALF],
        r2c_im: [f32; CFFT_HALF],
    }

    static FFT_PLAN: OnceLock<FftPlan> = OnceLock::new();

    fn fft_plan() -> &'static FftPlan {
        FFT_PLAN.get_or_init(|| {
            let mut bit_rev_9 = [0u16; CFFT_HALF];
            let shift9 = u16::BITS - (CFFT_LOG2 - 1);
            for (q, slot) in bit_rev_9.iter_mut().enumerate() {
                *slot = (q as u16).reverse_bits() >> shift9;
            }
            let mut swap_pairs = [(0u16, 0u16); SWAP_PAIR_COUNT];
            let mut pair_idx = 0usize;
            let shift10 = u16::BITS - CFFT_LOG2;
            for i in 0..CFFT {
                let j = ((i as u16).reverse_bits() >> shift10) as usize;
                if i < j {
                    swap_pairs[pair_idx] = (i as u16, j as u16);
                    pair_idx += 1;
                }
            }
            assert_eq!(pair_idx, SWAP_PAIR_COUNT);
            let (mut fwd_re, mut fwd_im) = ([0.0f32; CFFT], [0.0f32; CFFT]);
            let (mut inv_re, mut inv_im) = ([0.0f32; CFFT], [0.0f32; CFFT]);
            for stage in 2..CFFT_LOG2 {
                let half = 1usize << stage;
                let len = (half << 1) as f64;
                for k in 0..half {
                    let angle = 2.0 * std::f64::consts::PI * (k as f64) / len;
                    let (sin, cos) = angle.sin_cos();
                    let (c, s) = (cos as f32, sin as f32);
                    fwd_re[half + k] = c;
                    fwd_im[half + k] = -s;
                    inv_re[half + k] = c;
                    inv_im[half + k] = s;
                }
            }
            let mut r2c_re = [0.0f32; CFFT_HALF];
            let mut r2c_im = [0.0f32; CFFT_HALF];
            for k in 0..CFFT_HALF {
                let angle = std::f64::consts::PI * (k as f64) / (CFFT as f64);
                let (sin, cos) = angle.sin_cos();
                r2c_re[k] = (-sin) as f32;
                r2c_im[k] = (-cos) as f32;
            }
            FftPlan {
                bit_rev_9,
                swap_pairs,
                fwd_re,
                fwd_im,
                inv_re,
                inv_im,
                r2c_re,
                r2c_im,
            }
        })
    }

    /// Packs `input` (zero-padded to `N`) as `x[2n] + i x[2n+1]` in
    /// bit-reversed order with the first stage done: its upper half is zero,
    /// so each stage-0 butterfly is a copy.
    #[inline]
    fn pack_zero_padded_input(input: &[f32; BLOCK], re: &mut [f32; CFFT], im: &mut [f32; CFFT], plan: &FftPlan) {
        for q in 0..CFFT_HALF {
            let j = plan.bit_rev_9[q] as usize;
            let even = input[2 * j];
            let odd = input[2 * j + 1];
            re[2 * q] = even;
            re[2 * q + 1] = even;
            im[2 * q] = odd;
            im[2 * q + 1] = odd;
        }
    }

    #[inline]
    fn bit_reverse_swap(re: &mut [f32; CFFT], im: &mut [f32; CFFT], plan: &FftPlan) {
        for &(i, j) in &plan.swap_pairs {
            re.swap(i as usize, j as usize);
            im.swap(i as usize, j as usize);
        }
    }

    #[inline(always)]
    fn fft_butterfly_block(
        are: &mut [f32],
        aim: &mut [f32],
        bre: &mut [f32],
        bim: &mut [f32],
        wr: &[f32],
        wi: &[f32],
    ) {
        let len = are
            .len()
            .min(aim.len())
            .min(bre.len())
            .min(bim.len())
            .min(wr.len())
            .min(wi.len());
        let are = &mut are[..len];
        let aim = &mut aim[..len];
        let bre = &mut bre[..len];
        let bim = &mut bim[..len];
        let wr = &wr[..len];
        let wi = &wi[..len];
        for k in 0..len {
            let (ar, ai) = (are[k], aim[k]);
            let (br, bi) = (bre[k], bim[k]);
            let (cr, ci) = (wr[k], wi[k]);
            let tr = br * cr - bi * ci;
            let ti = br * ci + bi * cr;
            are[k] = ar + tr;
            aim[k] = ai + ti;
            bre[k] = ar - tr;
            bim[k] = ai - ti;
        }
    }

    /// In-place radix-2 DIT 1024-point FFT over split real/imaginary arrays
    /// already in bit-reversed order (unnormalized both ways) so butterfly
    /// stages auto-vectorize cleanly.
    #[inline(always)]
    fn fft1024<const INVERSE: bool, const SKIP_STAGE0: bool>(re: &mut [f32; CFFT], im: &mut [f32; CFFT], plan: &FftPlan) {
        // Stage 0 (half = 1): twiddle is (1.0, 0.0).
        if !SKIP_STAGE0 {
            for (rc, ic) in re.chunks_exact_mut(2).zip(im.chunks_exact_mut(2)) {
                let (ar, br) = (rc[0], rc[1]);
                let (ai, bi) = (ic[0], ic[1]);
                rc[0] = ar + br;
                rc[1] = ar - br;
                ic[0] = ai + bi;
                ic[1] = ai - bi;
            }
        }
        // Stage 1 (half = 2): twiddles 1 and -i (forward) or i (inverse).
        for (rc, ic) in re.chunks_exact_mut(4).zip(im.chunks_exact_mut(4)) {
            let (u0r, u0i) = (rc[0], ic[0]);
            let (t0r, t0i) = (rc[2], ic[2]);
            rc[0] = u0r + t0r;
            ic[0] = u0i + t0i;
            rc[2] = u0r - t0r;
            ic[2] = u0i - t0i;
            let (u1r, u1i) = (rc[1], ic[1]);
            let (v1r, v1i) = (rc[3], ic[3]);
            let (t1r, t1i) = if INVERSE { (-v1i, v1r) } else { (v1i, -v1r) };
            rc[1] = u1r + t1r;
            ic[1] = u1i + t1i;
            rc[3] = u1r - t1r;
            ic[3] = u1i - t1i;
        }
        let (tw_re, tw_im) = if INVERSE {
            (&plan.inv_re, &plan.inv_im)
        } else {
            (&plan.fwd_re, &plan.fwd_im)
        };
        for stage in 2..CFFT_LOG2 {
            let half = 1usize << stage;
            let step = half << 1;
            let wr = &tw_re[half..step];
            let wi = &tw_im[half..step];
            for (rc, ic) in re.chunks_exact_mut(step).zip(im.chunks_exact_mut(step)) {
                let (are, bre) = rc.split_at_mut(half);
                let (aim, bim) = ic.split_at_mut(half);
                fft_butterfly_block(are, aim, bre, bim, wr, wi);
            }
        }
    }

    /// [`fft1024`] compiled for AVX2+FMA: the same operations (no FMA
    /// contraction, so bit-exact with the scalar build), the butterfly
    /// stages auto-vectorized 8 floats wide.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn fft1024_avx2<const INVERSE: bool, const SKIP_STAGE0: bool>(
        re: &mut [f32; CFFT],
        im: &mut [f32; CFFT],
        plan: &FftPlan,
    ) {
        fft1024::<INVERSE, SKIP_STAGE0>(re, im, plan);
    }

    /// [`fft1024`], through [`fft1024_avx2`] where AVX2+FMA are present.
    fn fft1024_dispatch<const INVERSE: bool, const SKIP_STAGE0: bool>(
        re: &mut [f32; CFFT],
        im: &mut [f32; CFFT],
        plan: &FftPlan,
    ) {
        #[cfg(target_arch = "x86_64")]
        if has_avx2_fma() {
            // SAFETY: AVX2 and FMA were detected at runtime.
            unsafe { fft1024_avx2::<INVERSE, SKIP_STAGE0>(re, im, plan) };
            return;
        }
        fft1024::<INVERSE, SKIP_STAGE0>(re, im, plan);
    }

    /// The packed transform to the real input's bins 0..1024 (`dst`, one
    /// `BLOCK` of re and im); bin 0's imaginary part (Nyquist) is dropped.
    fn r2c_unpack(src_re: &[f32; CFFT], src_im: &[f32; CFFT], dst_re: &mut [f32], dst_im: &mut [f32], plan: &FftPlan) {
        let (dst_re, dst_im) = (&mut dst_re[..CFFT], &mut dst_im[..CFFT]);
        dst_re[0] = src_re[0] + src_im[0];
        dst_im[0] = 0.0;
        dst_re[CFFT_HALF] = src_re[CFFT_HALF];
        dst_im[CFFT_HALF] = -src_im[CFFT_HALF];
        for k in 1..CFFT_HALF {
            let nk = CFFT - k;
            let (ar, ai) = (src_re[k], src_im[k]);
            let (br, bi) = (src_re[nk], src_im[nk]);
            let er = 0.5 * (ar + br);
            let ei = 0.5 * (ai - bi);
            let dr = 0.5 * (ar - br);
            let di = 0.5 * (ai + bi);
            let (tr, ti) = (plan.r2c_re[k], plan.r2c_im[k]);
            let pr = tr * dr - ti * di;
            let pi = tr * di + ti * dr;
            dst_re[k] = er + pr;
            dst_im[k] = ei + pi;
            dst_re[nk] = er - pr;
            dst_im[nk] = pi - ei;
        }
    }

    /// Bins 0..1024 (Nyquist zero) packed in place for the inverse 1024-point
    /// transform; scaled so the result matches the full 2048-point inverse.
    fn c2r_pack(re: &mut [f32; CFFT], im: &mut [f32; CFFT], plan: &FftPlan) {
        im[0] = re[0];
        re[CFFT_HALF] *= 2.0;
        im[CFFT_HALF] *= -2.0;
        for k in 1..CFFT_HALF {
            let nk = CFFT - k;
            let (ar, ai) = (re[k], im[k]);
            let (br, bi) = (re[nk], im[nk]);
            let er = ar + br;
            let ei = ai - bi;
            let dr = ar - br;
            let di = ai + bi;
            let (tr, ti) = (plan.r2c_re[k], plan.r2c_im[k]);
            let pr = tr * dr + ti * di;
            let pi = tr * di - ti * dr;
            re[k] = er + pr;
            im[k] = ei + pi;
            re[nk] = er - pr;
            im[nk] = pi - ei;
        }
    }

    /// Scalar complex multiply-accumulate: `acc += x * h` over `BLOCK` bins.
    #[inline]
    fn cmac_scalar(acc_re: &mut [f32], acc_im: &mut [f32], xr: &[f32], xi: &[f32], ir: &[f32], ii: &[f32]) {
        for b in 0..BLOCK {
            let (xr, xi, ir_v, ii_v) = (xr[b], xi[b], ir[b], ii[b]);
            acc_re[b] += xr * ir_v - xi * ii_v;
            acc_im[b] += xr * ii_v + xi * ir_v;
        }
    }

    /// AVX2 and FMA are present (detected once).
    #[cfg(target_arch = "x86_64")]
    fn has_avx2_fma() -> bool {
        static HAS: OnceLock<bool> = OnceLock::new();
        *HAS.get_or_init(|| is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"))
    }

    /// [`cmac_scalar`] with AVX2+FMA, 16 bins per iteration (unaligned
    /// loads: the rings and partitions are plain `Vec<f32>`).
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn cmac_avx2(acc_re: &mut [f32], acc_im: &mut [f32], xr: &[f32], xi: &[f32], ir: &[f32], ii: &[f32]) {
        use std::arch::x86_64::*;
        const _: () = assert!(BLOCK.is_multiple_of(16));
        let (acc_re, acc_im) = (&mut acc_re[..BLOCK], &mut acc_im[..BLOCK]);
        let (xr, xi, ir, ii) = (&xr[..BLOCK], &xi[..BLOCK], &ir[..BLOCK], &ii[..BLOCK]);
        let (dre, dim) = (acc_re.as_mut_ptr(), acc_im.as_mut_ptr());
        let (xre, xim, hre, him) = (xr.as_ptr(), xi.as_ptr(), ir.as_ptr(), ii.as_ptr());
        let mut i = 0usize;
        // SAFETY: every slice was cut to `BLOCK` floats (a multiple of 16),
        // so every unaligned 8-float load/store is in bounds.
        unsafe {
            while i < BLOCK {
                let mut ar0 = _mm256_loadu_ps(dre.add(i));
                let mut ai0 = _mm256_loadu_ps(dim.add(i));
                let xr0 = _mm256_loadu_ps(xre.add(i));
                let xi0 = _mm256_loadu_ps(xim.add(i));
                let hr0 = _mm256_loadu_ps(hre.add(i));
                let hi0 = _mm256_loadu_ps(him.add(i));

                let mut ar1 = _mm256_loadu_ps(dre.add(i + 8));
                let mut ai1 = _mm256_loadu_ps(dim.add(i + 8));
                let xr1 = _mm256_loadu_ps(xre.add(i + 8));
                let xi1 = _mm256_loadu_ps(xim.add(i + 8));
                let hr1 = _mm256_loadu_ps(hre.add(i + 8));
                let hi1 = _mm256_loadu_ps(him.add(i + 8));

                ar0 = _mm256_fmadd_ps(xr0, hr0, ar0);
                ar0 = _mm256_fnmadd_ps(xi0, hi0, ar0);
                ai0 = _mm256_fmadd_ps(xr0, hi0, ai0);
                ai0 = _mm256_fmadd_ps(xi0, hr0, ai0);

                ar1 = _mm256_fmadd_ps(xr1, hr1, ar1);
                ar1 = _mm256_fnmadd_ps(xi1, hi1, ar1);
                ai1 = _mm256_fmadd_ps(xr1, hi1, ai1);
                ai1 = _mm256_fmadd_ps(xi1, hr1, ai1);

                _mm256_storeu_ps(dre.add(i), ar0);
                _mm256_storeu_ps(dim.add(i), ai0);
                _mm256_storeu_ps(dre.add(i + 8), ar1);
                _mm256_storeu_ps(dim.add(i + 8), ai1);
                i += 16;
            }
        }
    }

    pub struct Convolver {
        ir_re: Vec<f32>,
        ir_im: Vec<f32>,
        num_partitions: usize,
        ring_re: Vec<f32>,
        ring_im: Vec<f32>,
        ring_head: usize,
        fft_re: Box<[f32; CFFT]>,
        fft_im: Box<[f32; CFFT]>,
    }

    impl Convolver {
        /// From the title's impulse response, excluding its trailing marker.
        pub fn new(ir_slice: &[f32]) -> Option<Self> {
            let mut num_partitions = ir_slice.len() / N;
            if num_partitions > 0 && ir_slice[(num_partitions - 1) * N].to_bits() == MARKER {
                num_partitions -= 1;
            }
            if num_partitions == 0 {
                return None;
            }
            let mut ir_re = Vec::with_capacity(num_partitions * BLOCK);
            let mut ir_im = Vec::with_capacity(num_partitions * BLOCK);
            for p in 0..num_partitions {
                let part = &ir_slice[p * N..(p + 1) * N];
                for b in 0..BLOCK {
                    ir_re.push(part[2 * b]);
                    ir_im.push(part[2 * b + 1]);
                }
            }
            Some(Self {
                ir_re,
                ir_im,
                num_partitions,
                ring_re: vec![0.0; num_partitions * BLOCK],
                ring_im: vec![0.0; num_partitions * BLOCK],
                ring_head: 0,
                fft_re: Box::new([0.0; CFFT]),
                fft_im: Box::new([0.0; CFFT]),
            })
        }

        pub fn process(&mut self, input: &[f32; BLOCK], gains: [f32; 2], output: &mut [f32]) {
            let plan = fft_plan();
            // A single NaN or infinity would contaminate every bin and stay
            // in the ring for the entire response (LarpCity #5132).
            let clean;
            let input = if input.iter().all(|s| s.is_finite()) {
                input
            } else {
                clean = input.map(|s| if s.is_finite() { s } else { 0.0 });
                &clean
            };
            pack_zero_padded_input(input, &mut self.fft_re, &mut self.fft_im, plan);
            fft1024_dispatch::<false, true>(&mut self.fft_re, &mut self.fft_im, plan);

            let head = self.ring_head;
            let head_offset = head * BLOCK;
            r2c_unpack(
                &self.fft_re,
                &self.fft_im,
                &mut self.ring_re[head_offset..head_offset + BLOCK],
                &mut self.ring_im[head_offset..head_offset + BLOCK],
                plan,
            );

            let split = head_offset + BLOCK;
            let (ring_re_first, ring_re_second) = self.ring_re.split_at(split);
            let (ring_im_first, ring_im_second) = self.ring_im.split_at(split);
            let (ir_re_first, ir_re_second) = self.ir_re.split_at(split);
            let (ir_im_first, ir_im_second) = self.ir_im.split_at(split);

            let acc_re = &mut self.fft_re[..BLOCK];
            let acc_im = &mut self.fft_im[..BLOCK];
            acc_re.fill(0.0);
            acc_im.fill(0.0);
            #[cfg(target_arch = "x86_64")]
            let avx2 = has_avx2_fma();
            for (rr, ri, ir, ii) in [
                (ring_re_first, ring_im_first, ir_re_first, ir_im_first),
                (ring_re_second, ring_im_second, ir_re_second, ir_im_second),
            ] {
                for (((xr, xi), ir_p), ii_p) in rr
                    .chunks_exact(BLOCK)
                    .rev()
                    .zip(ri.chunks_exact(BLOCK).rev())
                    .zip(ir.chunks_exact(BLOCK))
                    .zip(ii.chunks_exact(BLOCK))
                {
                    #[cfg(target_arch = "x86_64")]
                    if avx2 {
                        // SAFETY: AVX2 and FMA were detected at run time.
                        unsafe { cmac_avx2(acc_re, acc_im, xr, xi, ir_p, ii_p) };
                        continue;
                    }
                    cmac_scalar(acc_re, acc_im, xr, xi, ir_p, ii_p);
                }
            }

            self.ring_head = if head + 1 == self.num_partitions {
                0
            } else {
                head + 1
            };

            c2r_pack(&mut self.fft_re, &mut self.fft_im, plan);
            bit_reverse_swap(&mut self.fft_re, &mut self.fft_im, plan);
            fft1024_dispatch::<true, false>(&mut self.fft_re, &mut self.fft_im, plan);

            // The second half of the 2048 samples (overlap-save), packed
            // even/odd in the upper half of the complex result.
            let gain_start = gains[0];
            let gain_step = (gains[1] - gains[0]) / (BLOCK as f32);
            for (j, out) in output[..BLOCK].chunks_exact_mut(2).enumerate() {
                let i0 = 2 * j;
                let g0 = gain_start + gain_step * (i0 as f32);
                let g1 = gain_start + gain_step * ((i0 + 1) as f32);
                out[0] = self.fft_re[CFFT_HALF + j] * IFFT_SCALE * g0;
                out[1] = self.fft_im[CFFT_HALF + j] * IFFT_SCALE * g1;
            }
        }
    }

    #[cfg(test)]
    #[test]
    fn convolution_keeps_partition_order_as_ring_wraps() {
        let weights = [0.5, 0.25, -0.125];
        let mut ir = vec![0.0; N * (weights.len() + 1)];
        for (i, &weight) in weights.iter().enumerate() {
            ir[i * N] = weight;
        }
        ir[weights.len() * N] = f32::from_bits(MARKER);
        let mut convolver = Convolver::new(&ir).unwrap();
        let inputs = [1.0, 3.0, -2.0, 0.0, 5.0, -4.0, 0.5, 1.0];
        let mut output = [0.0; BLOCK];
        for (i, &value) in inputs.iter().enumerate() {
            convolver.process(&[value; BLOCK], [0.5, 1.0], &mut output);
            let expected: f32 = weights
                .iter()
                .zip(inputs[..=i].iter().rev())
                .map(|(w, x)| w * x)
                .sum();
            for (j, &sample) in output.iter().enumerate() {
                let gain = 0.5 + 0.5 * j as f32 / BLOCK as f32;
                assert!(
                    (sample - expected * gain).abs() < 1e-5,
                    "block {i}, sample {j}"
                );
            }
        }
    }
}

/// One block of work.
#[repr(C)]
pub struct Command {
    gains: [f32; 2],
    input: *const f32,
    output: *mut f32,
    reserved: u64,
}

pub extern "system" fn XDspConnectWithMaximumStreamLimit(
    base: *mut c_void,
    base_length: u32,
    ir_seconds: u32,
    max_streams: u32,
    max_channels: u32,
    out: *mut *mut Dsp,
) -> HRESULT {
    if base.is_null()
        || !(0x1_0000..=0x1F40_0000).contains(&base_length)
        || ir_seconds > 0x80
        || max_streams > 0x100
        || max_channels > 2
    {
        return E_INVALIDARG;
    }
    if out.is_null() {
        return E_POINTER;
    }
    tracing::debug!(
        base_length,
        ir_seconds,
        max_streams,
        max_channels,
        "audio DSP: connected"
    );
    let dsp = Box::new(Dsp {
        max_streams,
        active: Mutex::new(0),
    });
    // SAFETY: checked non-null.
    unsafe { out.write(Box::into_raw(dsp)) };
    S_OK
}

pub extern "system" fn XDspDisconnect(dsp: *mut Dsp) -> HRESULT {
    if dsp.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: made by `XDspConnectWithMaximumStreamLimit`; disconnected once.
    let active = *unsafe { &*dsp }.active.lock().unwrap_or_else(|e| e.into_inner());
    if active != 0 {
        tracing::warn!(active, "audio DSP: disconnected with streams still active; keeping connection alive for them");
        return S_OK;
    }
    drop(unsafe { Box::from_raw(dsp) });
    S_OK
}

fn valid(desc: &StreamDesc) -> bool {
    let (kind, options, frames, channels) = (desc.kind, desc.options, desc.frames, desc.channels);
    let shape = if kind == CONVOLUTION {
        (1..=2).contains(&channels)
            && matches!(frames, 0x200 | 0x400)
            && options & NOT_FOR_CONVOLUTION == 0
    } else {
        channels == 1 && matches!(frames, 0x200 | 0x400 | 0x800)
    };
    shape && (options & STEREO_OPTIONS == 0 || channels == 2)
}

pub extern "system" fn XDspActivate(
    dsp: *mut Dsp,
    desc: *const StreamDesc,
    status: *mut *const Status,
    stream: *mut *mut Stream,
) -> HRESULT {
    if status.is_null() || stream.is_null() {
        return E_POINTER;
    }
    if dsp.is_null() || desc.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: checked non-null; the title passes its description.
    let desc = unsafe { &*desc };
    if !valid(desc) {
        return E_INVALIDARG;
    }
    let (kind, options, frames, channels) = (desc.kind, desc.options, desc.frames, desc.channels);
    tracing::trace!(
        kind,
        options,
        frames,
        channels,
        "audio DSP stream: activated"
    );
    {
        // SAFETY: a connection from `XDspConnectWithMaximumStreamLimit`.
        let dsp = unsafe { &*dsp };
        let mut active = dsp.active.lock().unwrap_or_else(|e| e.into_inner());
        if *active >= dsp.max_streams {
            return E_OUTOFMEMORY;
        }
        *active += 1;
    }
    let conv = if kind == CONVOLUTION && channels == 1 && frames == conv::BLOCK as u32 {
        let (ir, ir_floats) = (desc.ir, desc.ir_floats);
        // SAFETY: the title's impulse response, `ir_floats` floats, read
        // (copied) here at activation as the hardware takes it.
        let ir = (!ir.is_null() && ir_floats != 0)
            .then(|| unsafe { std::slice::from_raw_parts(ir, ir_floats as usize) });
        ir.and_then(conv::Convolver::new)
    } else {
        None
    };
    static IDS: AtomicU32 = AtomicU32::new(0);
    let async_mode = conv.is_some() && asynchronous();
    let new = Box::new(Stream {
        dsp,
        frames: desc.frames,
        channels: desc.channels,
        status: Box::new(UnsafeCell::new(Status {
            submitted: 0,
            completed: 0,
            reserved: 0,
            result: S_OK,
        })),
        id: IDS.fetch_add(1, Ordering::Relaxed),
        asynchronous: async_mode,
        blocks: Blocks::default(),
        conv: Mutex::new(conv),
    });
    // SAFETY: checked non-null.
    unsafe {
        status.write(new.status.get().cast_const());
        stream.write(Box::into_raw(new));
    }
    S_OK
}

pub extern "system" fn XDspDeactivate(stream: *mut Stream) -> HRESULT {
    if stream.is_null() {
        return E_INVALIDARG;
    }
    // Wait for any in-flight worker block before freeing the stream.
    // SAFETY: made by `XDspActivate`, not yet deactivated.
    unsafe { &(*stream).blocks }.drain();
    // SAFETY: made by `XDspActivate`; deactivated once.
    let stream = unsafe { Box::from_raw(stream) };
    // SAFETY: the connection outlives its streams.
    let dsp = unsafe { &*stream.dsp };
    *dsp.active.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
    S_OK
}

/// Submits one block: mono 1024-frame convolution runs asynchronously on
/// high-priority DSP workers (`LARP_AUDIO_ASYNC`, default on) off the title's
/// mixer thread; other modes write silence and complete at once.
pub extern "system" fn XDspSubmitCommand(
    stream: *mut Stream,
    command: *const Command,
    ticket: *mut u32,
) -> HRESULT {
    if stream.is_null() || command.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: a stream from `XDspActivate`, the title's command.
    let (s, command) = unsafe { (&*stream, &*command) };
    let status = s.status.get();
    // SAFETY: only the submitting thread writes `submitted`.
    let next = unsafe { std::ptr::read_volatile(&raw const (*status).submitted) }.wrapping_add(1);
    let input = if s.asynchronous {
        let copy = !command.output.is_null() && !command.input.is_null();
        s.blocks.reserve(copy, next).map(|mut block| {
            // SAFETY: mono 1024-frame convolution input block.
            let raw = unsafe { std::slice::from_raw_parts(command.input, conv::BLOCK) };
            block.clear();
            block.extend_from_slice(raw);
            block
        })
    } else {
        None
    };
    let job = Job {
        stream: s,
        input,
        title_input: command.input,
        gains: command.gains,
        output: command.output,
        ticket: next,
    };
    // SAFETY: the status block is read by title code on other threads.
    unsafe { std::ptr::write_volatile(&raw mut (*status).submitted, next) };
    if !ticket.is_null() {
        // SAFETY: optional out parameter.
        unsafe { ticket.write(next) };
    }
    if s.asynchronous {
        if let Err(job) = workers().send(s.id as usize, job) {
            run(job);
        }
    } else {
        run(job);
    }
    S_OK
}

fn run(job: Job) {
    let Job { stream, input, title_input, gains, output, ticket } = job;
    // SAFETY: stream outlives its blocks (deactivation drains `in_flight`).
    let s = unsafe { &*stream };
    let mut result = S_OK;
    if !output.is_null() {
        let mut conv = s.conv.lock().unwrap_or_else(|e| e.into_inner());
        let inline;
        let given: Option<&[f32; conv::BLOCK]> = match input.as_deref() {
            Some(copied) => copied.try_into().ok(),
            None if !title_input.is_null() && conv.is_some() => {
                // The title can convolve in place. Finish reading its input
                // before borrowing any of the same samples for output.
                // SAFETY: synchronous submission keeps the full input block live.
                inline = unsafe { title_input.cast::<[f32; conv::BLOCK]>().read_unaligned() };
                Some(&inline)
            }
            None => None,
        };
        match (conv.as_mut(), given) {
            (Some(c), Some(in_arr)) => {
                // SAFETY: output holds one block and input is a private copy.
                let out_slice = unsafe { std::slice::from_raw_parts_mut(output, conv::BLOCK) };
                let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    c.process(in_arr, gains, out_slice);
                }));
                if ran.is_err() {
                    tracing::error!("audio DSP: convolution panicked; outputting silence and disabling stream reverb");
                    out_slice.fill(0.0);
                    *conv = None;
                    result = E_FAIL;
                }
            }
            _ => {
                let samples = (s.frames * s.channels) as usize;
                // SAFETY: title's output buffer holds one block of the stream.
                unsafe { std::ptr::write_bytes(output, 0, samples) };
            }
        }
    }
    let status = s.status.get();
    // SAFETY: release fence ensures output samples are visible before `completed`.
    unsafe {
        std::ptr::write_volatile(&raw mut (*status).result, result);
        fence(Ordering::Release);
        std::ptr::write_volatile(&raw mut (*status).completed, ticket);
    }
    if s.asynchronous {
        s.blocks.complete(input);
    }
}

#[cfg(test)]
#[test]
fn full_stream_parks_until_one_completion_and_drains_after_the_last() {
    use std::sync::{Arc, mpsc};
    use std::time::Instant;

    const TIMEOUT: Duration = Duration::from_secs(2);
    let blocks = Arc::new(Blocks::default());
    let wait_for_park = |expected| {
        let start = Instant::now();
        loop {
            let state = blocks.state.lock().unwrap();
            assert_eq!(state.in_flight, expected);
            if state.waiters == 1 {
                break;
            }
            drop(state);
            assert!(start.elapsed() < TIMEOUT, "waiter did not park");
            std::thread::yield_now();
        }
    };

    let mut first = blocks.reserve(true, 1).unwrap();
    first.push(0.25);
    assert!(blocks.reserve(false, 2).is_none());
    let (sent, received) = mpsc::channel();
    let producer = Arc::clone(&blocks);
    let submit = std::thread::spawn(move || sent.send(producer.reserve(true, 3)).unwrap());
    wait_for_park(2);
    blocks.complete(Some(first));
    let third = received.recv_timeout(TIMEOUT).unwrap().unwrap();
    submit.join().unwrap();
    assert_eq!(third, [0.25]);
    assert_eq!(blocks.state.lock().unwrap().in_flight, 2);

    // A command without a copy still releases its slot. Teardown must wait
    // for the remaining command before the owner can reclaim the stream.
    blocks.complete(None);
    let (sent, received) = mpsc::channel();
    let owner = Arc::clone(&blocks);
    let deactivate = std::thread::spawn(move || {
        owner.drain();
        sent.send(()).unwrap();
    });
    wait_for_park(1);
    blocks.complete(Some(third));
    received.recv_timeout(TIMEOUT).unwrap();
    deactivate.join().unwrap();
    let state = blocks.state.lock().unwrap();
    assert_eq!((state.in_flight, state.waiters), (0, 0));
}

#[cfg(test)]
#[test]
fn in_place_convolution_silences_only_invalid_samples_across_blocks() {
    let mut dsp = Dsp {
        max_streams: 1,
        active: Mutex::new(0),
    };
    let mut ir = vec![0.0; 4 * conv::BLOCK];
    ir[0] = 0.75;
    ir[2 * conv::BLOCK] = -0.25;
    let mut reference = conv::Convolver::new(&ir).unwrap();
    let desc = StreamDesc {
        kind: CONVOLUTION,
        options: 0,
        frames: conv::BLOCK as u32,
        channels: 1,
        ir_floats: ir.len() as u32,
        ir: ir.as_ptr(),
    };
    let mut status = std::ptr::null();
    let mut stream = std::ptr::null_mut();
    assert_eq!(
        XDspActivate(&mut dsp, &desc, &mut status, &mut stream),
        S_OK
    );
    // Tests submit synchronously. Check the damaged block, its reverb tail
    // and the first block after the two-partition ring has wrapped.
    for block in 0..3 {
        let mut samples = [0.0; conv::BLOCK];
        if block == 0 {
            samples[23] = 1.0;
        }
        let gains = [0.5, 1.0];
        let mut expected = [0.0; conv::BLOCK];
        reference.process(&samples, gains, &mut expected);
        if block == 0 {
            samples[0] = f32::NAN;
            samples[99] = f32::INFINITY;
            samples[conv::BLOCK - 1] = f32::NEG_INFINITY;
        }
        let buffer = samples.as_mut_ptr();
        let command = Command {
            gains,
            input: buffer,
            output: buffer,
            reserved: 0,
        };
        let mut ticket = 0;
        assert_eq!(XDspSubmitCommand(stream, &command, &mut ticket), S_OK);
        assert_eq!(ticket, block + 1);
        assert_eq!(samples, expected);
        assert_eq!(samples.iter().any(|&x| x != 0.0), block < 2);
    }
    assert_eq!(XDspDeactivate(stream), S_OK);
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dsp",
        dlls: &["chad.dll"],
        exports: vec![
            hle_export!(XDspConnectWithMaximumStreamLimit),
            hle_export!(XDspDisconnect),
            hle_export!(XDspActivate),
            hle_export!(XDspDeactivate),
            hle_export!(XDspSubmitCommand),
        ],
    }
}
