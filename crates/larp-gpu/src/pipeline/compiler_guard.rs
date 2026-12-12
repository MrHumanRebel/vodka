//! Narrow port of iceboerg00/larp-amd fdfe2bd (GPL-3.0) via
//! VGLALALA/vodka-rdna bbd26617 (v1.2.3). Only the D3D12 call is in SEH.

use larp_shader::emit::host::{PipelineDesc, create_pipeline};
use windows::Win32::Graphics::Direct3D12::ID3D12PipelineState;
use windows::core::Result;

/// The offline host uses the selected hardware device. WARP uses the
/// shader crate's direct creator and never enters this function.
pub(crate) unsafe fn offline(desc: PipelineDesc<'_>) -> Result<ID3D12PipelineState> {
    // SAFETY: the offline host keeps the descriptor and its data live.
    unsafe { create(desc, "", "offline") }
}

/// The caller must supply a valid, live D3D12 descriptor and device.
pub(crate) unsafe fn create(
    desc: PipelineDesc<'_>,
    _name: &str,
    _mode: &str,
) -> Result<ID3D12PipelineState> {
    #[cfg(all(windows, target_env = "msvc", target_arch = "x86_64"))]
    if native::enabled() {
        // SAFETY: same preconditions as the direct D3D12 call below.
        return unsafe { native::guarded(desc, _name, _mode) };
    }
    // SAFETY: the caller keeps the referenced data alive.
    unsafe { create_pipeline(desc) }
}

#[cfg(all(windows, target_env = "msvc", target_arch = "x86_64"))]
mod native {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::core::{GUID, HRESULT, Interface, Type};

    use super::{PipelineDesc, Result};

    fn policy(amd: bool, wine: bool, value: Option<&str>) -> bool {
        amd && !wine
            && !value.is_some_and(|v| {
                ["0", "off", "false"]
                    .iter()
                    .any(|s| v.trim().eq_ignore_ascii_case(s))
            })
    }

    pub(super) fn enabled() -> bool {
        // Check the hardware selected by the host, never the console's
        // synthetic adapter. Even an explicit "on" cannot opt other GPUs in.
        let amd = larp_shader::emit::host_is_amd();
        if !amd {
            return false;
        }
        static ENABLED: OnceLock<bool> = OnceLock::new();
        *ENABLED.get_or_init(|| {
            let value = std::env::var("LARP_COMPILER_GUARD").ok();
            policy(amd, crate::host::on_wine(), value.as_deref())
        })
    }

    #[repr(C)]
    #[derive(Default)]
    struct Fault {
        instruction: usize,
        module_base: usize,
        read_address: usize,
    }

    unsafe extern "C" {
        fn larp_guard_compute(
            device: *mut c_void,
            desc: *const D3D12_COMPUTE_PIPELINE_STATE_DESC,
            iid: *const GUID,
            out: *mut *mut c_void,
            fault: *mut Fault,
        ) -> HRESULT;
        fn larp_guard_graphics(
            device: *mut c_void,
            desc: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC,
            iid: *const GUID,
            out: *mut *mut c_void,
            fault: *mut Fault,
        ) -> HRESULT;
        fn larp_guard_stream(
            device: *mut c_void,
            desc: *const D3D12_PIPELINE_STATE_STREAM_DESC,
            iid: *const GUID,
            out: *mut *mut c_void,
            fault: *mut Fault,
        ) -> HRESULT;
    }

    pub(super) unsafe fn guarded(
        desc: PipelineDesc<'_>,
        name: &str,
        mode: &str,
    ) -> Result<ID3D12PipelineState> {
        let mut fault = Fault::default();
        let mut out = std::ptr::null_mut();
        let iid = &ID3D12PipelineState::IID;
        // SAFETY: each arm pairs the descriptor with its required COM
        // interface. The C shim makes one synchronous call, never into Rust.
        let hr = unsafe {
            match desc {
                PipelineDesc::Compute(device, d) => {
                    larp_guard_compute(device.as_raw(), d, iid, &mut out, &mut fault)
                }
                PipelineDesc::Graphics(device, d) => {
                    larp_guard_graphics(device.as_raw(), d, iid, &mut out, &mut fault)
                }
                PipelineDesc::Stream(device, d) => {
                    larp_guard_stream(device.as_raw(), d, iid, &mut out, &mut fault)
                }
            }
        };
        if fault.module_base != 0 {
            tracing::error!(
                mode,
                blob = name,
                shaders = %crate::pipeline::blobs::label_now(),
                at = %format_args!("amdxc64.dll+{:#x}", fault.instruction - fault.module_base),
                read = %format_args!("{:#x}", fault.read_address),
                "host pipeline: driver shader compiler fault caught by LARP_COMPILER_GUARD (0xc0000005)"
            );
        }
        // SAFETY: this call requested ID3D12PipelineState.
        unsafe { finish(hr, out) }
    }

    // Preserve the exact HRESULT on ordinary failure and only take
    // ownership of a successfully returned interface, as windows-rs does.
    unsafe fn finish(hr: HRESULT, out: *mut c_void) -> Result<ID3D12PipelineState> {
        hr.ok()?;
        // SAFETY: a successful call returned the requested pipeline interface.
        unsafe { ID3D12PipelineState::from_abi(out) }
    }

    #[cfg(test)]
    mod tests {
        use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, HMODULE};
        use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_RECORD;
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

        use super::{Fault, finish, policy};

        #[test]
        fn compiler_guard_preserves_failed_hresult_without_a_pipeline() {
            use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_OUTOFMEMORY};
            for hr in [E_FAIL, E_INVALIDARG, E_OUTOFMEMORY] {
                // SAFETY: no output interface is required for a failure.
                let result = unsafe { finish(hr, std::ptr::null_mut()) };
                assert_eq!(result.unwrap_err().code(), hr);
            }
        }

        #[test]
        fn compiler_guard_only_on_native_amd_unless_disabled() {
            for value in [None, Some("1"), Some(" ON "), Some("true"), Some("unknown")] {
                assert!(policy(true, false, value));
                assert!(!policy(false, false, value));
                assert!(!policy(true, true, value));
            }
            for value in ["0", " Off ", "FALSE"] {
                assert!(!policy(true, false, Some(value)));
            }
        }

        #[test]
        fn compiler_guard_only_accepts_near_null_reads_in_the_compiler_image() {
            unsafe extern "C" {
                fn larp_compiler_filter(
                    record: *const EXCEPTION_RECORD,
                    compiler: HMODULE,
                    fault: *mut Fault,
                ) -> i32;
            }
            // Supply the test image as the expected module. No real fault,
            // driver, D3D12 device or invalid pointer dereference is needed.
            let image = unsafe { GetModuleHandleW(std::ptr::null()) };
            assert!(!image.is_null());
            let accepts = |r: &EXCEPTION_RECORD, module| {
                let mut fault = Fault::default();
                // SAFETY: the filter inspects a live synthetic record only.
                unsafe { larp_compiler_filter(r, module, &mut fault) == 1 }
            };
            // SAFETY: the record contains only integral fields and pointers.
            let mut r: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
            r.ExceptionCode = EXCEPTION_ACCESS_VIOLATION;
            r.ExceptionAddress = image.cast();
            r.NumberParameters = 2;
            r.ExceptionInformation[1] = 8;
            assert!(accepts(&r, image));
            assert!(!accepts(&r, std::ptr::null_mut()));
            let other = unsafe { GetModuleHandleW(windows::core::w!("ntdll.dll").as_ptr()) };
            assert!(!other.is_null() && other != image);
            assert!(!accepts(&r, other));
            for op in [1, 8] {
                r.ExceptionInformation[0] = op;
                assert!(!accepts(&r, image));
            }
            r.ExceptionInformation[0] = 0;
            r.ExceptionInformation[1] = 0x10000;
            assert!(!accepts(&r, image));
            r.ExceptionInformation[1] = 8;
            r.ExceptionFlags = 1;
            assert!(!accepts(&r, image));
            r.ExceptionFlags = 0;
            r.NumberParameters = 1;
            assert!(!accepts(&r, image));
            r.NumberParameters = 2;
            r.ExceptionCode = 0xe06d7363u32 as i32; // MSVC C++ exception
            assert!(!accepts(&r, image));
        }
    }
}
