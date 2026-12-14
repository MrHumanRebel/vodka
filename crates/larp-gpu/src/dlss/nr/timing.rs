//! Sparse local GPU timestamps, adapted from somacoder's VODKA #272.
//! One sample at a time. A delayed list can only postpone the next sample.
use super::{Host, ID3D12GraphicsCommandList};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_QUERY_HEAP_DESC, D3D12_QUERY_HEAP_TYPE_TIMESTAMP, D3D12_QUERY_TYPE_TIMESTAMP,
    D3D12_RANGE, ID3D12QueryHeap, ID3D12Resource,
};

pub(super) struct Timer {
    heap: ID3D12QueryHeap,
    readback: ID3D12Resource,
    hz: u64,
    pending: Option<(u64, u64)>,
}

impl Timer {
    pub(super) fn new(host: &Host) -> Option<Self> {
        if !tracing::enabled!(tracing::Level::DEBUG) {
            return None;
        }
        let hz = host.graphics_timestamp_frequency()?;
        let desc = D3D12_QUERY_HEAP_DESC {
            Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
            Count: 4,
            NodeMask: 0,
        };
        let mut heap = None;
        // SAFETY: a fixed-size timestamp heap owned by the NR session.
        unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.ok()?;
        Some(Self {
            heap: heap?,
            readback: host.read_back_buffer(crate::hostmem::Pool::FrameGen, 32)?,
            hz,
            pending: None,
        })
    }

    pub(super) fn idle(&self) -> bool {
        self.pending.is_none()
    }

    pub(super) fn mark(&self, list: &ID3D12GraphicsCommandList, index: u32) {
        // SAFETY: the open list records four ordered timestamps. No other
        // list can touch this heap until the submission's fence passes.
        unsafe {
            list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, index);
            if index == 3 {
                list.ResolveQueryData(
                    &self.heap,
                    D3D12_QUERY_TYPE_TIMESTAMP,
                    0,
                    4,
                    &self.readback,
                    0,
                );
            }
        }
    }

    pub(super) fn submitted(&mut self, fence: u64, serial: u64) {
        self.pending = Some((fence, serial));
    }

    pub(super) fn reap(&mut self, finished: u64) {
        let Some((fence, serial)) = self.pending else {
            return;
        };
        if finished < fence || finished == u64::MAX {
            return;
        }
        self.pending = None;
        let range = D3D12_RANGE { Begin: 0, End: 32 };
        let mut data = std::ptr::null_mut();
        // SAFETY: the resolve has completed and the buffer holds four u64s.
        let ticks = unsafe {
            if self.readback.Map(0, Some(&range), Some(&mut data)).is_err() || data.is_null() {
                return;
            }
            let ticks = data.cast::<[u64; 4]>().read_unaligned();
            self.readback.Unmap(0, Some(&D3D12_RANGE::default()));
            ticks
        };
        if ticks.is_sorted() {
            let us = |ticks: u64| ticks as f64 * 1_000_000.0 / self.hz as f64;
            tracing::debug!(
                serial,
                gpu_eval_us = us(ticks[2] - ticks[1]),
                gpu_pass_us = us(ticks[3] - ticks[0]),
                "DLSS neural rendering: GPU timing"
            );
        }
    }
}
