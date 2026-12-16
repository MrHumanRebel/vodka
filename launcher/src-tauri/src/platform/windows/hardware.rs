use crate::hardware::Hardware;
#[cfg(test)]
#[path = "../linux/hardware.rs"]
mod linux_tests;
pub fn detect() -> Hardware {
    use windows::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::{
            Graphics::Dxgi::{
                CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1,
                IDXGIFactory6,
            },
            System::SystemInformation::OSVERSIONINFOW,
        },
        core::Interface,
    };

    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // DXGI fills the adapter descriptor and ntdll fills the sized version structure.
    let adapter = unsafe {
        CreateDXGIFactory1::<IDXGIFactory1>()
            .ok()
            .and_then(|factory| {
                let preferred = factory.cast::<IDXGIFactory6>().ok();
                (0..)
                    .map_while(|index| {
                        preferred
                            .as_ref()
                            .map_or_else(
                                || factory.EnumAdapters1(index),
                                |factory| {
                                    factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                                        index,
                                        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                                    )
                                },
                            )
                            .ok()
                    })
                    .filter_map(|adapter| adapter.GetDesc1().ok().map(|desc| (adapter, desc)))
                    .find(|(_, desc)| {
                        desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0
                            && (desc.DedicatedVideoMemory > 0
                                || matches!(desc.VendorId, 0x10de | 0x1002 | 0x8086))
                    })
            })
    };
    let os = if unsafe { RtlGetVersion(&mut version) }.is_ok() {
        let name = if version.dwBuildNumber >= 22000 {
            "Windows 11"
        } else {
            "Windows"
        };
        format!(
            "{name} · {}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        )
    } else {
        "Windows".into()
    };
    // Query the same adapter we name, including on hybrid systems.
    let driver = adapter.as_ref().and_then(|(device, desc)| {
        let version = unsafe { device.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok()? as u64;
        (version != 0).then(|| driver_version(desc.VendorId, version))
    });
    let adapter = adapter.map(|(_, desc)| desc);
    let gpu = adapter.as_ref().map(|desc| {
        String::from_utf16_lossy(&desc.Description)
            .trim_end_matches('\0')
            .to_owned()
    });
    Hardware {
        driver,
        arch: crate::hardware::architecture(gpu.as_deref()),
        gpu,
        vendor_id: adapter.as_ref().map(|desc| desc.VendorId),
        vram_bytes: adapter.map(|desc| desc.DedicatedVideoMemory),
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os,
    }
}

#[cfg(any(windows, test))]
fn driver_version(vendor: u32, version: u64) -> String {
    if vendor == 0x10de {
        let (major, minor) = crate::pcsetup::nvidia_version(version);
        return format!("{major}.{minor:02}");
    }
    let [a, b, c, d] = [48, 32, 16, 0].map(|shift| (version >> shift) & 0xffffu64);
    format!("UMD {a}.{b}.{c}.{d}")
}

#[test]
fn only_nvidia_uses_marketing_driver_numbers() {
    let version = (32u64 << 48) | (15 << 16) | 7216;
    assert_eq!(driver_version(0x10de, version), "572.16");
    assert_eq!(driver_version(0x1002, version), "UMD 32.0.15.7216");
}
