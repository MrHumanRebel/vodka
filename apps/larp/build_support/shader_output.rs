use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// Only update a folder created by this build. The loader scans regular
/// files, so keep temporary files inside the marker directory.
pub fn stage(dir: &Path, built: &[PathBuf]) -> io::Result<bool> {
    let marker = dir.join(".vodka-build");
    match fs::create_dir(dir) {
        Ok(()) => fs::create_dir(&marker)?,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            if !marker.is_dir() || dir.is_symlink() || marker.is_symlink() {
                return Ok(false);
            }
        }
        Err(e) => return Err(e),
    }
    for source in built {
        let name = source.file_name().unwrap();
        let dest = dir.join(name);
        let bytes = fs::read(source)?;
        if fs::read(&dest).is_ok_and(|current| current == bytes) {
            continue;
        }
        let part = marker.join(name);
        fs::write(&part, bytes)?;
        fs::rename(part, dest)?;
    }
    Ok(true)
}
