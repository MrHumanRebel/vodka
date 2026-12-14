//! Local, opt-in model discovery. Only the driver's NGX core loads the model.
use super::{Host, Map, Ngx, OnceLock, succeeded};
use std::fs::{File, OpenOptions};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::path::{Component, Path, PathBuf, Prefix};

const RUNTIME: &str = "nvngx_dlssnr.dll";
const SIGNER: &str = "NVIDIA Corporation";
const INVALID: &str = "Invalid NVIDIA signature on nvngx_dlssnr.dll";
const MISSING: &str = "Missing NVIDIA-signed dlss/nvngx_dlssnr.dll";
const NO_NGX: &str = "The NVIDIA NGX core is unavailable";
const NOT_LOCAL: &str = "Use absolute local NGX model folders without redirects";
const UNVERIFIED: &str = "Cannot verify all local copies of nvngx_dlssnr.dll";

fn supported(vendor: u32, wine: bool, name: &str) -> bool {
    if vendor != 0x10de || wine {
        return false;
    }
    let name = name.to_ascii_uppercase();
    let mut parts = name.trim_end_matches('\0').split_ascii_whitespace();
    if !parts.any(|word| word == "GEFORCE") || parts.next() != Some("RTX") {
        return false;
    }
    let Some(model) = parts.next() else {
        return false;
    };
    let digits = model
        .strip_suffix("TI")
        .or_else(|| model.strip_suffix('D'))
        .unwrap_or(model);
    matches!(digits.as_bytes(), [b'5', b'0', b'1'..=b'9', b'0'..=b'9'])
}

fn drive_letter(path: &Path) -> Option<u8> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => Some(drive),
        _ => None,
    }
}

// Reject UNC, network drives, SUBST aliases and ambiguous relative locations
// before walking any directories. NGX's global search policy is unchanged.
fn local(path: &Path) -> bool {
    let Some(drive) = drive_letter(path) else {
        return false;
    };
    if !path.has_root()
        || !path.components().skip(2).all(
            |c| matches!(c, Component::Normal(name) if !name.as_encoded_bytes().contains(&b':')),
        )
    {
        return false;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryDosDeviceW(name: *const u16, target: *mut u16, len: u32) -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let name = [u16::from(drive), b':' as u16, 0];
    let mut target = [0u16; 1024];
    // SAFETY: terminated drive name and writable buffer. The first string
    // is the current mapping. Require a direct device, never a path alias.
    let n = unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
    let first = target[..n as usize]
        .split(|&c| c == 0)
        .next()
        .unwrap_or_default();
    let device = String::from_utf16_lossy(first);
    if !device
        .strip_prefix(r"\Device\")
        .is_some_and(|s| !s.is_empty() && !s.contains('\\'))
    {
        return false;
    }
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    // SAFETY: a terminated drive root. Only removable, fixed or RAM disks.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

// Pin every checked component against rename and reparse changes until
// NGX has finished using the search path, including delayed feature loads.
struct LocalCopy {
    _parents: Vec<File>,
    model: File,
}

fn open_component(path: &Path, directory: bool) -> Result<Option<File>, &'static str> {
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const REPARSE_POINT: u32 = 0x400;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(1)
        .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS);
    if directory {
        // Include FILE_LIST_DIRECTORY so the read-only share is enforced
        // even for an ancestor whose attributes alone would need no share.
        options.access_mode(0x81); // FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(UNVERIFIED),
    };
    let metadata = file.metadata().map_err(|_| UNVERIFIED)?;
    if metadata.file_attributes() & REPARSE_POINT != 0 || metadata.is_dir() != directory {
        return Err(NOT_LOCAL);
    }
    Ok(Some(file))
}

fn resolved_path(file: &File) -> Result<PathBuf, &'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFinalPathNameByHandleW(file: RawHandle, path: *mut u16, len: u32, flags: u32) -> u32;
    }
    let mut path = vec![0u16; 32768];
    // SAFETY: live handle and writable UTF-16 buffer. Zero flags request
    // the normalized DOS path of the open file.
    let n = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            path.as_mut_ptr(),
            path.len() as u32,
            0,
        )
    } as usize;
    if n == 0 || n >= path.len() {
        return Err(UNVERIFIED);
    }
    Ok(std::ffi::OsString::from_wide(&path[..n]).into())
}

fn file_id(file: &File) -> Result<[u64; 3], &'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: RawHandle,
            class: i32,
            data: *mut u8,
            size: u32,
        ) -> i32;
    }
    // FILE_ID_INFO contains a volume serial and a 128-bit file ID.
    let mut id = [0u64; 3];
    // SAFETY: FileIdInfo (18), live handle, aligned output of the exact size.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            id.as_mut_ptr().cast(),
            size_of_val(&id) as u32,
        )
    };
    (ok != 0).then_some(id).ok_or(UNVERIFIED)
}

fn same_location(path: &Path, resolved: &Path) -> bool {
    // The handle uses a verbatim drive prefix even for an ordinary DOS
    // path. Compare the drive and each component, preserving non-UTF8 names.
    let name = |c: Component<'_>| c.as_os_str().to_ascii_lowercase();
    local(resolved)
        && drive_letter(resolved) == drive_letter(path)
        && resolved
            .components()
            .skip(2)
            .map(name)
            .eq(path.components().skip(2).map(name))
}

fn local_copy(dir: &Path) -> Result<Option<LocalCopy>, &'static str> {
    if !local(dir) {
        return Err(NOT_LOCAL);
    }
    // OPEN_REPARSE_POINT protects only the last component of an open.
    // Walk outwards from the drive root, never opening a child of a link.
    let mut parents = Vec::new();
    for parent in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let Some(handle) = open_component(parent, true)? else {
            return Ok(None);
        };
        parents.push(handle);
    }
    let path = dir.join(RUNTIME);
    let Some(model) = open_component(&path, false)? else {
        return Ok(None);
    };
    if !same_location(&path, &resolved_path(&model)?) {
        return Err(NOT_LOCAL);
    }
    Ok(Some(LocalCopy {
        _parents: parents,
        model,
    }))
}

fn verify_copy(dir: &Path) -> Result<Option<LocalCopy>, &'static str> {
    let Some(copy) = local_copy(dir)? else {
        return Ok(None);
    };
    let path = dir.join(RUNTIME);
    // Do not expose paths or certificate details in diagnostics.
    crate::streamline::verify_signed_by(&path, SIGNER).map_err(|_| INVALID)?;
    let verified = open_component(&path, false)?.ok_or(UNVERIFIED)?;
    if file_id(&verified)? != file_id(&copy.model)? {
        return Err(UNVERIFIED);
    }
    Ok(Some(copy))
}

fn require_signed<T>(
    copies: impl IntoIterator<Item = Result<Option<T>, &'static str>>,
) -> Result<Vec<T>, &'static str> {
    let mut signed = Vec::new();
    for copy in copies {
        if let Some(copy) = copy? {
            signed.push(copy);
        }
    }
    if signed.is_empty() {
        Err(MISSING)
    } else {
        Ok(signed)
    }
}

fn capability(available: Option<i32>, needs_driver: Option<i32>) -> Result<(), &'static str> {
    if needs_driver.is_some_and(|value| value != 0) {
        Err("Update the NVIDIA driver for Neural Rendering")
    } else if available != Some(1) {
        Err("NGX does not offer Neural Rendering on this device")
    } else {
        Ok(())
    }
}

fn probe(ngx: &Ngx) -> Result<(), &'static str> {
    let _held = crate::dlss::lock();
    let mut params = std::ptr::null_mut();
    // SAFETY: the core writes a private map owned by this call.
    let result = unsafe { (ngx.capability)(&mut params) };
    if !succeeded(result) || params.is_null() {
        return Err("NGX capability query failed");
    }
    let map = Map {
        params,
        layout: ngx.layout,
    };
    let result = capability(
        map.get_i32(c"DLSSNR.Available"),
        map.get_i32(c"DLSSNR.NeedsUpdatedDriver"),
    );
    // SAFETY: release the private map once, under the same NGX lock.
    unsafe { (ngx.destroy)(params) };
    result
}

pub(super) fn check(host: &Host) -> Result<(), &'static str> {
    // Cache both rejection and success. Correcting the runtime requires restart.
    static CHECK: OnceLock<Result<Vec<LocalCopy>, &'static str>> = OnceLock::new();
    CHECK
        .get_or_init(|| {
            let desc = host
                .nr_adapter()
                .ok_or("Cannot identify the selected GPU")?;
            if !supported(
                desc.VendorId,
                crate::host::on_wine(),
                &String::from_utf16_lossy(&desc.Description),
            ) {
                return Err("Requires a GeForce RTX 50 GPU on Windows");
            }
            let ngx = crate::dlss::ngx().ok_or(NO_NGX)?;
            let exe = std::env::current_exe().map_err(|_| "Cannot locate the program folder")?;
            let program = exe.parent().ok_or("Cannot locate the program folder")?;
            let dirs = std::iter::once(program).chain(ngx.search_dirs.iter().map(Path::new));
            let copies = require_signed(dirs.map(verify_copy))?;
            probe(ngx)?;
            Ok(copies)
        })
        .as_ref()
        .map(|_| ())
        .map_err(|e| *e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_adapter_must_be_native_geforce_50() {
        for name in [
            "NVIDIA GeForce RTX 5090 Laptop GPU",
            "GeForce RTX 5070 Ti",
            "NVIDIA GeForce RTX 5080\0",
        ] {
            assert!(supported(0x10de, false, name));
            assert!(!supported(0x10de, true, name));
            assert!(!supported(0x1002, false, name));
            assert!(!supported(0x8086, false, name));
        }
        for name in [
            "NVIDIA GeForce RTX 4090",
            "GeForce RTX 3070",
            "RTX 5000 Ada",
            "GeForce RTX 5000",
            "GeForce RTX 50900",
            "",
        ] {
            assert!(!supported(0x10de, false, name));
        }
    }

    #[test]
    fn missing_unknown_or_old_driver_falls_back() {
        assert!(capability(None, None).is_err());
        assert!(capability(Some(0), Some(0)).is_err());
        assert!(capability(Some(1), Some(1)).is_err());
        assert!(capability(Some(1), Some(0)).is_ok());
    }

    #[test]
    fn no_driver_only_or_mixed_signer_fallback() {
        assert_eq!(require_signed::<()>([Ok(None)]), Err(MISSING));
        assert_eq!(require_signed([Ok(Some(())), Err(INVALID)]), Err(INVALID));
        assert_eq!(require_signed([Ok(None), Ok(Some(()))]), Ok(vec![()]));
        assert!(!local(Path::new(r"\\server\share")));
        assert!(!local(Path::new("relative")));
        assert!(!local(Path::new(r"F:\models\..\other")));
    }

    #[test]
    fn model_walk_rejects_redirected_paths() {
        let exe = std::env::current_exe().unwrap();
        let opened = open_component(&exe, false).unwrap().unwrap();
        let resolved = resolved_path(&opened).unwrap();
        assert!(same_location(&exe, &resolved));
        assert!(!same_location(&exe.with_file_name(RUNTIME), &resolved));
        assert!(!same_location(
            &exe,
            Path::new(r"\\?\UNC\server\share\nvngx_dlssnr.dll")
        ));
        // Windows normally supplies this compatibility junction. Exercise
        // it read-only, including systems denying directory listing on it.
        if let Some(drive) = std::env::var_os("SystemDrive") {
            let link = PathBuf::from(drive).join(r"\Users\All Users");
            if std::fs::symlink_metadata(&link).is_ok_and(|m| m.file_attributes() & 0x400 != 0) {
                assert!(local_copy(&link.join("missing-nr-child")).is_err());
            }
        }
    }

    #[test]
    fn ordinary_local_model_is_pinned_and_still_requires_a_signature() {
        let root = std::env::temp_dir().join(format!("larp-nr-path-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join(RUNTIME);
        std::fs::write(&path, b"unsigned model").unwrap();
        let direct = local_copy(&root).unwrap().unwrap();
        assert_eq!(
            file_id(&direct.model).unwrap(),
            file_id(&File::open(&path).unwrap()).unwrap()
        );
        assert!(std::fs::rename(&root, root.with_extension("moved")).is_err());
        assert!(matches!(verify_copy(&root), Err(INVALID)));
        drop(direct);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn unsigned_executable_is_rejected_offline() {
        let unsigned = std::env::current_exe().unwrap();
        assert!(crate::streamline::verify_signed_by(&unsigned, SIGNER).is_err());
    }
}
