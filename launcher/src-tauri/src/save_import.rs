//! Import a whole save tree on the destination volume. Only the final two
//! renames touch active saves. A failed second rename rolls the first one back.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result, bail, ensure};

// Share the runtime's read-only layout parser. Discovery cannot prune saves.
#[allow(dead_code)]
#[path = "../../../crates/larp-hle/src/modules/xgamesave/layout.rs"]
pub(crate) mod save_layout;

pub(crate) const TITLE: &str = "7952987A";

use save_layout::linked;

fn plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !linked(&m))
}

fn data_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !linked(&m) && m.len() > 0)
}

// Discovery is best effort. Import separately requires every entry to copy.
fn entries(dir: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(dir).into_iter().flatten().flatten()
}

fn modified_seconds(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

/// Use the same version and manifest date as the runtime, without migrating
/// legacy blobs, pruning older versions or clearing staged writes.
fn story_date(slot: &fs::DirEntry) -> Option<u64> {
    let file = slot.file_name();
    let name = file.to_str()?;
    if !name.starts_with("SARC") || name.contains('.') || !plain_dir(&slot.path()) {
        return None;
    }
    if !name.contains('~') {
        let legacy = save_layout::legacy_name(name)?;
        let versioned = save_layout::container_dir(slot.path().parent()?, &legacy);
        if versioned.try_exists().ok()? {
            // Runtime migration defers to a committed slot and refuses to
            // overwrite a torn one. Do not count its stale predecessor.
            if !plain_dir(&versioned) {
                return None;
            }
            for child in fs::read_dir(&versioned).ok()? {
                if save_layout::version_number(child.ok()?.file_name().to_str()?).is_some() {
                    return None;
                }
            }
        }
        return save_layout::legacy_contents(&slot.path())
            .ok()?
            .blobs
            .into_iter()
            .filter(|(_, _, size)| *size > 0)
            .map(|(_, path, _)| modified_seconds(&path))
            .max();
    }

    let (path, manifest) = current_version(&slot.path()).ok()??;
    (!manifest.blobs.is_empty() && data_file(&path.join("0")))
        .then(|| modified_seconds(&path.join(save_layout::MANIFEST)))
}

/// Read-only counterpart of xgamesave::current. A first write may have only
/// a staged version. Once a version number is occupied, one must be readable.
fn current_version(dir: &Path) -> io::Result<Option<(PathBuf, save_layout::Manifest)>> {
    let mut versions = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if let Some(n) = save_layout::version_number(&entry.file_name().to_string_lossy()) {
            versions.push((n, entry.path()));
        }
    }
    if versions.is_empty() {
        return Ok(None);
    }
    versions.sort_unstable_by_key(|(n, _)| std::cmp::Reverse(*n));
    for (_, path) in versions {
        // A torn version permits fallback. A read error stops recovery.
        if let Some(manifest) = save_layout::complete_manifest(&path)? {
            return Ok(Some((path, manifest)));
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "no complete committed save version",
    ))
}

pub(crate) fn story_slots(saves: &Path) -> (usize, u64) {
    let mut slots = 0;
    let mut newest = 0;
    if !plain_dir(saves) {
        return (0, 0);
    }
    for profile in entries(saves).filter(|e| plain_dir(&e.path())) {
        for title in entries(&profile.path()).filter(|e| plain_dir(&e.path())) {
            for time in entries(&title.path()).filter_map(|slot| story_date(&slot)) {
                slots += 1;
                newest = newest.max(time);
            }
        }
    }
    (slots, newest)
}

// Unlike best-effort discovery, a staged scan must not skip unreadable entries.
fn staged_dirs(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            dirs.push(entry.path());
        }
    }
    Ok(dirs)
}

// Match xgamesave::versioned_folder. The readable prefix can be truncated
// by the writer, so the manifest parser checks the hash against the full name.
fn versioned_name(dir: &Path) -> Option<&str> {
    let (name, hash) = dir.file_name()?.to_str()?.rsplit_once('~')?;
    (hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(name)
}

fn legacy_save_name(dir: &Path) -> Option<String> {
    let name = save_layout::legacy_name(dir.file_name()?.to_str()?)?;
    let slot = name
        .strip_prefix("SARC")
        .is_some_and(|digits| digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()));
    (name == "Player" || slot).then_some(name)
}

fn validate_legacy(title: &Path, dir: &Path, name: &str) -> io::Result<()> {
    // Deletion must quarantine the legacy path even for a committed save.
    if !plain_dir(dir) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Migration leaves the legacy folder alone when a committed version
    // already owns this name. A staged write alone does not supersede it.
    let canonical = save_layout::container_dir(title, name);
    if canonical.try_exists()? && current_version(&canonical)?.is_some() {
        return Ok(());
    }
    save_layout::legacy_contents(dir).map(|_| ())
}

fn validate_staged_saves(saves: &Path) -> Result<()> {
    let mut unusable = Vec::new();
    for profile in staged_dirs(saves)? {
        for title in staged_dirs(&profile)? {
            // A file at a container path can block the runtime's next write.
            // Check every direct entry, including legacy names before migration.
            for entry in fs::read_dir(&title)? {
                let entry = entry?;
                let path = entry.path();
                if let Some(prefix) = versioned_name(&path) {
                    let name =
                        save_layout::legacy_name(prefix).unwrap_or_else(|| prefix.to_owned());
                    let blocked = if entry.file_type()?.is_dir() {
                        current_version(&path).is_err()
                    } else {
                        // A backup with a hash-like suffix need not occupy the
                        // actual container path the runtime will try to open.
                        save_layout::container_dir(&title, &name)
                            .as_os_str()
                            .eq_ignore_ascii_case(path.as_os_str())
                    };
                    if blocked {
                        unusable.push(name);
                    }
                } else if let Some(name) = legacy_save_name(&path)
                    && validate_legacy(&title, &path, &name).is_err()
                {
                    unusable.push(name);
                }
            }
        }
    }
    unusable.sort_unstable();
    unusable.dedup();
    ensure!(
        unusable.is_empty(),
        "Unusable save containers: {}. Choose another backup.",
        unusable.join(", ")
    );
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<u64> {
    // A mapped drive and its UNC path need not canonicalize alike. Never
    // descend into our own randomly named staging folder through an alias.
    let staging_name = to.parent().and_then(Path::file_name);
    let mut pending = vec![(from.to_owned(), to.to_owned())];
    let mut copied = 0;
    while let Some((dir, dest)) = pending.pop() {
        fs::create_dir(&dest)?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let target = dest.join(entry.file_name());
            // DirEntry::metadata does not follow symlinks.
            let metadata = entry.metadata()?;
            if linked(&metadata) || !(metadata.is_file() || metadata.is_dir()) {
                bail!(
                    "Choose a plain copy of your saves without links or special files. Found {}",
                    entry.path().display()
                );
            }
            if metadata.is_dir() {
                ensure!(
                    Some(entry.file_name().as_os_str()) != staging_name,
                    "Choose a save folder separate from the current VODKA saves."
                );
                pending.push((entry.path(), target));
            } else {
                // Copy the contents into a fresh writable file. A read-only
                // backup must not lock the imported saves (pLexiiCoGrapher #1394).
                let source = entry.path();
                let mut input = fs::File::open(&source)
                    .with_context(|| format!("Opening {}", source.display()))?;
                let mut output = fs::File::create_new(&target)
                    .with_context(|| format!("Creating {}", target.display()))?;
                let bytes = io::copy(&mut input, &mut output)
                    .with_context(|| format!("Copying {}", source.display()))?;
                ensure!(bytes == metadata.len(), "Save changed while copying {}", source.display());
                copied += 1;
            }
        }
    }
    Ok(copied)
}

pub(crate) fn import_saves(source: &Path, data_dir: &Path) -> Result<String> {
    let saves = source.join(TITLE).join("saves");
    ensure!(
        plain_dir(&saves),
        "Choose a data folder with a regular saves directory: {}",
        source.display()
    );
    let from = fs::canonicalize(saves)?;
    let title = crate::config::data_dir(data_dir)?.join(TITLE);
    let to = title.join("saves");

    // Check the nearest existing ancestor before creating a directory that
    // could be inside the source. Resolve aliases in either direction.
    let parent = title
        .ancestors()
        .find(|p| p.exists())
        .context("Missing destination drive")?;
    if fs::canonicalize(parent)?.starts_with(&from)
        || (to.try_exists()? && from.starts_with(fs::canonicalize(&to)?))
    {
        bail!("Choose a save folder separate from the current VODKA saves.");
    }
    fs::create_dir_all(&title)?;
    let staging = tempfile::tempdir_in(&title)?;
    let staged = staging.path().join("saves");
    let copied = copy_tree(&from, &staged).context("Copying the saves")?;
    validate_staged_saves(&staged)?;
    ensure!(
        story_slots(&staged).0 > 0,
        "No story saves in {}",
        source.display()
    );

    let backup = install_staged_saves(&staged, &title)?;
    let note = backup.map_or_else(String::new, |path| {
        format!(
            " Your previous VODKA saves were kept in {}.",
            path.display()
        )
    });
    Ok(format!("Imported {copied} save files.{note}"))
}

fn install_staged_saves(staged: &Path, title: &Path) -> Result<Option<PathBuf>> {
    let to = title.join("saves");
    let backup = match fs::symlink_metadata(&to) {
        Ok(metadata) => {
            ensure!(
                metadata.is_dir() && !linked(&metadata),
                "Cannot replace {}. The active saves must be a regular directory.",
                to.display()
            );
            let stamp = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let backup = title.join(format!("saves-backup-{stamp}"));
            ensure!(
                !backup.try_exists()?,
                "Backup already exists. Please retry the import."
            );
            fs::rename(&to, &backup).with_context(|| format!("Backing up {}", to.display()))?;
            Some(backup)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).context("Checking the current saves"),
    };
    install_or_restore(staged, &to, backup.as_deref())?;
    Ok(backup)
}

fn install_or_restore(staged: &Path, to: &Path, backup: Option<&Path>) -> Result<()> {
    if let Err(error) = fs::rename(staged, to) {
        if let Some(backup) = backup {
            fs::rename(backup, to).with_context(|| {
                format!(
                    "Import failed ({error}). Restore your previous saves from {}",
                    backup.display()
                )
            })?;
        }
        return Err(error).context("Installing the imported saves");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY: &str = "saves/profile/game/SARC0001/save";

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn assert_unchanged(title: &Path) {
        assert_eq!(fs::read(title.join(LEGACY)).unwrap(), b"original");
        // No displaced saves, backups, or abandoned staging directories.
        assert_eq!(fs::read_dir(title).unwrap().count(), 1);
    }

    fn snapshot(root: &Path) -> std::collections::BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut tree = std::collections::BTreeMap::new();
        let mut pending = vec![root.to_owned()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let contents = if path.is_dir() {
                    pending.push(path.clone());
                    None
                } else {
                    Some(fs::read(&path).unwrap())
                };
                tree.insert(path.strip_prefix(root).unwrap().to_owned(), contents);
            }
        }
        tree
    }

    fn write_version(game: &Path, name: &str, version: &str, blobs: &[&str]) -> PathBuf {
        let dir = save_layout::container_dir(game, name).join(version);
        write(
            &dir.join("manifest"),
            &save_layout::manifest(name, "", blobs),
        );
        write(&dir.join("blobs"), &(blobs.len() as u32).to_le_bytes());
        for (i, blob) in blobs.iter().enumerate() {
            write(&dir.join(i.to_string()), blob.as_bytes());
        }
        dir
    }

    #[test]
    fn good_story_sibling_cannot_mask_broken_containers() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let saves = source.join(TITLE).join("saves");
        let game = saves.join("0009000000000001/default");
        let current = temp.path().join("current");
        write(&current.join(TITLE).join(LEGACY), b"original");
        write_version(&game, "SARC0001", "v1", &["story"]);
        let player = write_version(&game, "Player", "v2", &["settings"]);
        write(&player.join("manifest"), b"torn");
        write_version(&game, "Player", "v3.new", &["uncommitted"]);
        let slot = write_version(&game, "SARC0000", "v1", &["story", "extra"]);
        fs::remove_file(slot.join("1")).unwrap();
        assert_eq!(story_slots(&saves).0, 1);

        let before = snapshot(temp.path());
        let error = import_saves(&source, &current).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Unusable save containers: Player, SARC0000. Choose another backup."
        );
        assert_eq!(snapshot(temp.path()), before);
    }

    #[test]
    fn read_error_in_a_sibling_stops_recovery_but_a_torn_version_does_not() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let saves = source.join(TITLE).join("saves");
        let game = saves.join("profile/title");
        let current = temp.path().join("current");
        write(&current.join(TITLE).join(LEGACY), b"original");
        write_version(&game, "SARC0001", "v1", &["story"]);
        write_version(&game, "Player", "v9", &["settings"]);
        let newer = save_layout::container_dir(&game, "Player").join("v10/manifest");
        fs::create_dir_all(&newer).unwrap();
        let error = import_saves(&source, &current).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Unusable save containers: Player. Choose another backup."
        );
        assert_unchanged(&current.join(TITLE));

        fs::remove_dir(&newer).unwrap();
        write(&newer, b"torn");
        write_version(&game, "Settings", "v1", &[]);
        write_version(&game, "SARC0000", "v1", &["old"]);
        write_version(&game, "SARC0000", "v2", &[]);
        let partial = write_version(&game, "SARC0000", "v3", &["story", "extra"]);
        fs::remove_file(partial.join("1")).unwrap();
        assert_eq!(story_slots(&saves).0, 1);
        let before = snapshot(&saves);
        import_saves(&source, &current).unwrap();
        assert_eq!(snapshot(&saves), before);
        assert_eq!(snapshot(&current.join(TITLE).join("saves")), before);
    }

    #[test]
    fn broken_legacy_siblings_block_import_until_superseded() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let saves = source.join(TITLE).join("saves");
        let game = saves.join("profile/title");
        let current = temp.path().join("current");
        write(&current.join(TITLE).join(LEGACY), b"original");
        write_version(&game, "SARC0001", "v1", &["story"]);
        write(&game.join("SARC0002/save"), b"legacy");
        write(&game.join("SARC0002/.display"), b"\xff\xfe");
        write(&game.join("Player/settings"), b"legacy");
        write(&game.join("Player/.display"), b"\xff");
        write_version(&game, "Player", "v1.new", &["settings"]);
        assert_eq!(story_slots(&saves).0, 1);

        let before = snapshot(temp.path());
        let error = import_saves(&source, &current).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Unusable save containers: Player, SARC0002. Choose another backup."
        );
        assert_eq!(snapshot(temp.path()), before);

        write_version(&game, "Player", "v1", &["settings"]);
        write_version(&game, "SARC0002", "v2", &[]);
        let before = snapshot(&saves);
        import_saves(&source, &current).unwrap();
        assert_eq!(snapshot(&saves), before);
        assert_eq!(snapshot(&current.join(TITLE).join("saves")), before);
    }

    #[test]
    fn files_blocking_container_paths_reject_the_whole_import() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let saves = source.join(TITLE).join("saves");
        let game = saves.join("profile/title");
        let current = temp.path().join("current");
        write(&current.join(TITLE).join(LEGACY), b"original");
        write_version(&game, "SARC0001", "v1", &["story"]);
        write(&game.join("Player"), b"conflict");
        write(&game.join("SARC0000"), b"conflict");
        let reject = |expected: &str| {
            assert_eq!(story_slots(&saves).0, 1);
            let before = snapshot(temp.path());
            let error = import_saves(&source, &current).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("Unusable save containers: {expected}. Choose another backup.")
            );
            assert_eq!(snapshot(temp.path()), before);
        };
        reject("Player, SARC0000");

        fs::remove_file(game.join("Player")).unwrap();
        write_version(&game, "SARC0000", "v1", &[]);
        reject("SARC0000");

        // Isolate the versioned path collision from the legacy checks.
        fs::remove_file(game.join("SARC0000")).unwrap();
        let canonical = save_layout::container_dir(&game, "Player");
        write(&canonical, b"conflict");
        reject("Player");

        fs::remove_file(canonical).unwrap();
        write(&game.join("Player.bak"), b"backup");
        write(&game.join("SARC0000.old"), b"backup");
        write(&game.join("Player~0123456789abcdef"), b"unrelated");
        let before = snapshot(&saves);
        import_saves(&source, &current).unwrap();
        assert_eq!(snapshot(&current.join(TITLE).join("saves")), before);
    }

    #[test]
    fn unrelated_legacy_and_uncommitted_entries_are_copied_verbatim() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let saves = source.join(TITLE).join("saves");
        let game = saves.join("profile/title");
        let current = temp.path().join("current");
        write(&game.join("SARC0001/save"), b"legacy");
        write(&game.join("Player/settings"), b"legacy");
        write(&game.join("PlayerNotes/v1/manifest"), b"unrelated");
        write(&game.join("SARCnotes/.display"), b"\xff");
        write(&game.join("notes~x/v1/manifest"), b"notes");
        write(&game.join("old~0123456789abcdef.gone/v1/manifest"), b"gone");
        let staged = save_layout::container_dir(&game, "Settings");
        write(&staged.join("v1.new/manifest"), b"staged");
        write(&staged.join("v01/manifest"), b"not committed");
        let nested = save_layout::container_dir(&game.join("archive"), "Player");
        write(&nested.join("v1/manifest"), b"unrelated");
        let before = snapshot(&saves);
        import_saves(&source, &current).unwrap();
        assert_eq!(snapshot(&current.join(TITLE).join("saves")), before);
    }

    #[test]
    fn only_live_story_slots_are_discovered_and_imported() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let saves = source.join(TITLE).join("saves");
        let game = saves.join("profile/game");
        let current = temp.path().join("current");
        let title = current.join(TITLE);
        write(&title.join(LEGACY), b"original");

        write(&game.join("SARC0001/.display"), b"slot");
        write(&game.join("SARC0001/save"), b"");
        write(&game.join("settings"), b"unrelated");
        write(&game.join("SARC0002~x/v1/0"), b"no manifest");
        write(&game.join("SARC0003~x/v1/manifest"), b"no blob");
        for version in ["SARC0004~x.gone/v1", "SARC0005~x/v1.new", "SARC0006~x/v01"] {
            write(&game.join(version).join("0"), b"unused");
            write(&game.join(version).join("manifest"), b"unused");
        }
        assert_eq!(story_slots(&saves).0, 0);
        assert!(import_saves(&source, &current).is_err());
        assert_unchanged(&title);

        write(&game.join("SARC0001/save"), b"legacy");
        assert_eq!(story_slots(&saves).0, 1);
        import_saves(&source, &current).unwrap();
        assert_eq!(fs::read(title.join(LEGACY)).unwrap(), b"legacy");
        assert_eq!(
            fs::read(source.join(TITLE).join(LEGACY)).unwrap(),
            b"legacy"
        );
    }

    #[test]
    fn unusable_legacy_slots_never_displace_active_saves() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let saves = source.join(TITLE).join("saves");
        let game = saves.join("profile/game");
        let old = game.join("SARC0001");
        let current = temp.path().join("current");
        let title = current.join(TITLE);
        write(&title.join(LEGACY), b"original");
        let reject = || {
            assert_eq!(story_slots(&saves).0, 0);
            assert!(import_saves(&source, &current).is_err());
            assert_unchanged(&title);
        };
        write(&old.join("my notes"), b"personal notes");
        reject();
        write(&old.join("save"), b"story");
        write(&old.join(".display"), b"\xff\xfe");
        reject();
        write(&old.join(".display"), b"Slot 1");
        assert_eq!(story_slots(&saves).0, 1);
        let versioned = save_layout::container_dir(&game, "SARC0001").join("v1");
        write(&versioned.join("manifest"), b"torn");
        reject();
        write(
            &versioned.join("manifest"),
            &save_layout::manifest("SARC0001", "", &["save"]),
        );
        write(&versioned.join("0"), b"current");
        assert_eq!(story_slots(&saves).0, 1);
    }

    #[test]
    fn unreadable_newer_manifest_blocks_import_even_with_an_older_save() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let saves = source.join(TITLE).join("saves");
        let slot = save_layout::container_dir(&saves.join("profile/game"), "SARC0001");
        let current = temp.path().join("current");
        let title = current.join(TITLE);
        write(&title.join(LEGACY), b"original");
        write(&slot.join("v1/0"), b"good");
        write(
            &slot.join("v1/manifest"),
            &save_layout::manifest("SARC0001", "", &["save"]),
        );
        let bad = slot.join("v2/manifest");
        fs::create_dir_all(&bad).unwrap();
        assert!(save_layout::complete_manifest(&slot.join("v2")).is_err());
        assert_eq!(story_slots(&saves), (0, 0));
        assert!(import_saves(&source, &current).is_err());
        assert_unchanged(&title);

        fs::remove_dir(&bad).unwrap();
        assert_eq!(story_slots(&saves).0, 1);
        for bytes in [b"".as_slice(), b"torn"] {
            write(&bad, bytes);
            assert_eq!(story_slots(&saves).0, 1);
        }
    }

    #[test]
    fn newer_empty_version_hides_old_story_until_a_complete_save_exists() {
        let temp = tempfile::tempdir().unwrap();
        let saves = temp.path().join(TITLE).join("saves");
        let slot = save_layout::container_dir(&saves.join("profile/game"), "SARC0001");
        write(&slot.join("v1/0"), b"story");
        write(
            &slot.join("v1/manifest"),
            &save_layout::manifest("SARC0001", "", &["save"]),
        );
        assert_eq!(story_slots(&saves).0, 1);
        write(
            &slot.join("v2/manifest"),
            &save_layout::manifest("SARC0001", "", &[]),
        );
        assert_eq!(story_slots(&saves), (0, 0));

        write(&slot.join("v3/0"), b"story");
        write(
            &slot.join("v3/manifest"),
            &save_layout::manifest("SARC0001", "", &["save", "extra"]),
        );
        assert_eq!(story_slots(&saves), (0, 0));
        write(&slot.join("v3/1"), b"data");
        assert_eq!(story_slots(&saves).0, 1);
    }

    #[test]
    fn read_only_backup_imports_as_a_writable_save() {
        struct Restore(PathBuf, fs::Permissions);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, self.1.clone());
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("backup");
        let current = temp.path().join("current");
        let original = source.join(TITLE).join(LEGACY);
        let title = current.join(TITLE);
        let installed = title.join(LEGACY);
        write(&original, b"archive");
        write(&installed, b"existing");
        let mut permissions = fs::metadata(&original).unwrap().permissions();
        let _restore = Restore(original.clone(), permissions.clone());
        permissions.set_readonly(true);
        fs::set_permissions(&original, permissions).unwrap();

        import_saves(&source, &current).unwrap();
        assert_eq!(fs::read(&installed).unwrap(), b"archive");
        assert!(!fs::metadata(&installed).unwrap().permissions().readonly());
        fs::write(&installed, b"progress").unwrap();
        assert_eq!(fs::read(&original).unwrap(), b"archive");
        assert!(fs::metadata(&original).unwrap().permissions().readonly());
        let previous = fs::read_dir(&title).unwrap()
            .map(|e| e.unwrap().path()).find(|p| p != &title.join("saves")).unwrap();
        assert_eq!(fs::read(previous.join("profile/game/SARC0001/save")).unwrap(), b"existing");
    }

    #[test]
    fn repeated_imports_keep_each_previous_tree() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let current = temp.path().join("current");
        let title = current.join(TITLE);
        for data in [b"first", b"other", b"final"] {
            write(&source.join(TITLE).join(LEGACY), data);
            let message = import_saves(&source, &current).unwrap();
            assert_eq!(message.contains("saves-backup-"), data != b"first");
            assert_eq!(fs::read(title.join(LEGACY)).unwrap(), data);
        }

        let mut backups: Vec<_> = fs::read_dir(&title)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p != &title.join("saves"))
            .map(|p| fs::read(p.join("profile/game/SARC0001/save")).unwrap())
            .collect();
        backups.sort();
        assert_eq!(backups, [b"first".to_vec(), b"other".to_vec()]);
    }

    #[test]
    fn empty_or_overlapping_sources_leave_active_saves_in_place() {
        let temp = tempfile::tempdir().unwrap();
        let current = temp.path().join("current");
        let title = current.join(TITLE);
        let saves = title.join("saves");
        write(&title.join(LEGACY), b"original");
        let empty = temp.path().join("empty");
        fs::create_dir_all(empty.join(TITLE).join("saves")).unwrap();
        for source in [&empty, &current] {
            assert!(import_saves(source, &current).is_err());
            assert_unchanged(&title);
        }

        let nested = saves.join("nested");
        assert!(import_saves(&current, &nested).is_err());
        assert!(!nested.exists());
        write(&nested.join(TITLE).join(LEGACY), b"nested");
        assert!(import_saves(&nested, &current).is_err());
        assert_unchanged(&title);
    }

    #[test]
    fn failed_install_restores_the_backup() {
        let temp = tempfile::tempdir().unwrap();
        let title = temp.path();
        write(&title.join(LEGACY), b"original");
        let error = install_staged_saves(&title.join("missing"), title).unwrap_err();
        assert!(error.to_string().contains("Installing the imported saves"));
        assert_unchanged(title);
    }

    #[test]
    fn failed_rollback_keeps_and_identifies_the_backup() {
        let temp = tempfile::tempdir().unwrap();
        let title = temp.path();
        let backup = title.join("saves-backup-test");
        let active = title.join("saves");
        write(&backup.join("old"), b"original");
        // Simulate another writer recreating the active tree during the swap.
        write(&active.join("new"), b"other");
        let error = install_or_restore(&title.join("missing"), &active, Some(&backup)).unwrap_err();
        assert!(error.to_string().contains(&backup.display().to_string()));
        assert_eq!(fs::read(backup.join("old")).unwrap(), b"original");
        assert_eq!(fs::read(active.join("new")).unwrap(), b"other");
    }

    #[cfg(windows)]
    #[test]
    fn locked_source_file_does_not_displace_current_saves() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let slot = source.join(TITLE).join(LEGACY);
        write(&slot, b"valid");
        let _lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(slot)
            .unwrap();
        let current = temp.path().join("current");
        let title = current.join(TITLE);
        write(&title.join(LEGACY), b"original");
        let error = import_saves(&source, &current).unwrap_err();
        assert!(error.to_string().contains("Copying the saves"));
        assert_unchanged(&title);
    }

    #[cfg(unix)]
    #[test]
    fn linked_source_entry_is_rejected_without_following_it() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let current = temp.path().join("current");
        let title = current.join(TITLE);
        write(&title.join(LEGACY), b"original");
        write(&source.join(TITLE).join(LEGACY), b"valid");
        std::os::unix::fs::symlink(&source, source.join(TITLE).join("saves/loop")).unwrap();
        assert!(import_saves(&source, &current).is_err());
        assert_unchanged(&title);
    }
}
