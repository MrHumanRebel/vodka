//! On-disk save names and read-only version checks shared with the launcher's
//! import picker. Recovery, migration and cleanup stay in the runtime.

use std::path::{Path, PathBuf};

pub(super) const BLOB_COUNT: &str = "blobs";
pub(super) const MANIFEST: &str = "manifest";
/// Readable part of a container's folder name, at most.
const READABLE: usize = 100;

/// `name` as a file name: letters, digits, `-` and `_` stay, every other
/// byte becomes `%XX`. The result never contains a dot.
pub(super) fn file_name(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The name behind a file name from [`file_name`]; `None` for other files.
pub(super) fn decode(file: &str) -> Option<String> {
    if file.contains('.') {
        return None;
    }
    let mut out = Vec::new();
    let mut bytes = file.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

pub(super) fn linked(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

// decode() alone accepts unrelated names such as "my notes". Only the
// reversible encoding emitted by the legacy writer denotes a save or blob.
pub(crate) fn legacy_name(file: &str) -> Option<String> {
    let name = decode(file)?;
    file_name(&name).eq_ignore_ascii_case(file).then_some(name)
}

/// Per user and title, as documented.
pub(super) const QUOTA: u64 = 256 << 20;

pub(crate) struct Legacy {
    pub(crate) display: Option<String>,
    pub(crate) blobs: Vec<(String, PathBuf, u64)>,
}

/// Read-only structural checks shared by the import picker and migration.
/// One malformed blob or unreadable display name invalidates the whole slot.
pub(crate) fn legacy_contents(old: &Path) -> std::io::Result<Legacy> {
    use std::fs;
    use std::io::{Error, ErrorKind};

    let mut blobs = Vec::new();
    let mut budget = QUOTA;
    for entry in fs::read_dir(old)? {
        let entry = entry?;
        let Some(blob) = entry.file_name().to_str().and_then(legacy_name) else {
            continue;
        };
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || linked(&meta) || meta.len() > budget {
            return Err(Error::new(ErrorKind::InvalidData, "invalid legacy blob"));
        }
        budget -= meta.len();
        blobs.push((blob, path, meta.len()));
    }
    blobs.sort_by(|a, b| a.0.cmp(&b.0));
    if blobs.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(Error::new(ErrorKind::InvalidData, "duplicate legacy blob name"));
    }
    let display_path = old.join(".display");
    let display = match fs::symlink_metadata(&display_path) {
        Ok(m) if m.is_file() && !linked(&m) => Some(fs::read_to_string(&display_path)?),
        Ok(_) => return Err(Error::new(ErrorKind::InvalidData, "invalid legacy display name")),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    Ok(Legacy { display, blobs })
}

/// The container's folder: its name made safe, cut short, then `~` and a
/// hash of the exact name (64-bit FNV-1a, stable across builds).
pub(crate) fn container_dir(root: &Path, name: &str) -> PathBuf {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    let mut readable = file_name(name);
    readable.truncate(READABLE); // ASCII only
    root.join(format!("{readable}~{hash:016x}"))
}

/// The manifest: length-prefixed strings (u32 LE): container name, display
/// name, then each blob name.
pub(crate) fn manifest(name: &str, display: &str, blobs: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for s in [name, display].into_iter().chain(blobs.iter().copied()) {
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out
}

pub(super) struct Manifest {
    pub name: String,
    pub display: String,
    pub blobs: Vec<String>,
    /// Captured during validation, in manifest order. Never reused across operations.
    pub blob_sizes: Vec<u64>,
}

fn parse_manifest(bytes: &[u8]) -> Option<Manifest> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let (len, tail) = rest.split_first_chunk::<4>()?;
        let len = u32::from_le_bytes(*len) as usize;
        out.push(String::from_utf8(tail.get(..len)?.to_vec()).ok()?);
        rest = &tail[len..];
    }
    let mut fields = out.into_iter();
    Some(Manifest {
        name: fields.next()?,
        display: fields.next()?,
        blobs: fields.collect(),
        blob_sizes: Vec::new(),
    })
}

pub(super) fn version_number(name: &str) -> Option<u64> {
    let digits = name.strip_prefix('v')?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

// Both discovery and runtime recovery must stop at linked records. Treating
// one as a valid new version could cause an older real save to be pruned.
fn record_metadata(path: &Path) -> std::io::Result<std::fs::Metadata> {
    let meta = std::fs::symlink_metadata(path)?;
    if linked(&meta) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "linked save record"));
    }
    Ok(meta)
}

fn read_record(path: &Path) -> std::io::Result<Vec<u8>> {
    if !record_metadata(path)?.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid save record"));
    }
    std::fs::read(path)
}

/// The name, display name and blob names of a complete version. A torn
/// manifest, a different container or a missing blob permits an older version.
pub(super) fn complete_manifest(path: &Path) -> std::io::Result<Option<Manifest>> {
    if !record_metadata(path)?.is_dir() {
        return Ok(None);
    }
    let manifest = match read_record(&path.join(MANIFEST)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let Some(mut names) = parse_manifest(&manifest) else {
        return Ok(None);
    };
    // New versions commit the blob count before the manifest. A truncated
    // manifest may end exactly at a field boundary and still parse (#528).
    // Older versions have no count and retain their existing format.
    match read_record(&path.join(BLOB_COUNT)) {
        Ok(count) if count == (names.blobs.len() as u32).to_le_bytes() => {}
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let expected = container_dir(Path::new(""), &names.name);
    let actual = path.parent().and_then(Path::file_name);
    if !actual
        .zip(expected.file_name())
        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
    {
        return Ok(None);
    }
    names.blob_sizes.reserve_exact(names.blobs.len());
    let complete = (0..names.blobs.len()).try_fold(true, |ok, b| -> std::io::Result<bool> {
        match record_metadata(&path.join(b.to_string())) {
            Ok(m) => {
                names.blob_sizes.push(m.len());
                Ok(ok && m.is_file())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    })?;
    Ok(complete.then_some(names))
}
