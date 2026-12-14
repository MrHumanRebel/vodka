//! System: checks of the PC that the usual crashes and slowdowns come from
//! (pagefile, NVIDIA shader heap profile, GPU choice, hardware scheduling,
//! driver, game files, remappers and overlays, RAM and disk), each with its
//! fix where one can be applied from here, and the import of saves from a
//! LarpCity install.
//!
//! The graphics preset by VRAM is decided here ([`recommended_preset`]) but
//! applied by the frontend, which owns the launcher config and settings.ini.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::config::Config;

pub(crate) mod shaders;
mod sources;
pub(crate) use crate::platform::checks::*;
pub(crate) use shaders::{
    audit_shader_replace, release_shader_name, resolve_shader_replace_dir,
};
pub(crate) use sources::{SaveSource, find_saves};
include!(concat!(env!("OUT_DIR"), "/shipped_shaders.rs"));

pub(crate) const SHADOW_OD: &str = "nvidia-od/191ecaed66eea3b1.compute.dxil";

// The published v0.7.2 pack is unchanged in v0.7.3. Pin one digest over
// the sorted release manifest (name, NUL, binary SHA-256), including the
// guarded variant. Regenerate with bundled_shader_fingerprint when shipping
// changed replacements. Launcher-only builds never read Cargo's DXC outputs.
const SHADER_PACK_SHA256: &str = "0fa6e8f72eff21e413135767c7817a0e5c7a4218c5299b8c17e45dd4eca0fbd5";

fn shader_fingerprint(dir: &Path, names: &[&str]) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    let mut pack = Sha256::new();
    for &name in names {
        let mut file = fs::File::open(dir.join(name)).with_context(|| format!("Missing {name}"))?;
        let len = file.metadata()?.len();
        anyhow::ensure!((1..=16 * 1024 * 1024).contains(&len), "Invalid size for {name}");
        let mut digest = Sha256::new();
        let read = std::io::copy(&mut file.by_ref().take(len + 1), &mut digest)?;
        anyhow::ensure!(read == len, "Incomplete read of {name}");
        pack.update(name.as_bytes());
        pack.update([0]);
        pack.update(digest.finalize());
    }
    Ok(format!("{:x}", pack.finalize()))
}

fn bundled_fingerprint(dir: &Path) -> Result<String> {
    let mut names = RELEASE_SHADERS.to_vec();
    names.push(SHADOW_OD);
    names.sort_unstable();
    shader_fingerprint(dir, &names)
}

// The v0.7.1 updater copied the new DXIL but skipped these declarations.
// Keep this migration limited to the files that updater could have missed.
macro_rules! promoted_sidecars {
    (@file $name:expr) => {
        ($name, include_bytes!(concat!("../../../shaders/replace/", $name)))
    };
    ($($stem:literal),+ $(,)?) => {
        &[$(
            promoted_sidecars!(@file concat!($stem, ".cbvs")),
            promoted_sidecars!(@file concat!($stem, ".srvs")),
            promoted_sidecars!(@file concat!($stem, ".tsrvs")),
            promoted_sidecars!(@file concat!($stem, ".tuavs")),
        )+]
    };
}

const PROMOTED_SIDECARS: &[(&str, &[u8])] = promoted_sidecars!(
    "2dc364df5d3278b8.compute",
    "34fb51b8a0312e82.compute",
    "940c2635dc1312f4.compute",
    "f0c91b4d2578f5bf.compute",
);

fn unlinked_metadata(path: &Path) -> Option<fs::Metadata> {
    let meta = fs::symlink_metadata(path).ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return None; // Includes directory junctions.
        }
    }
    (!meta.is_symlink()).then_some(meta)
}

fn restore_promoted_sidecars(dir: &Path) {
    use std::io::{ErrorKind, Write};

    if !unlinked_metadata(dir).is_some_and(|m| m.is_dir()) {
        return;
    }
    for &(name, bytes) in PROMOTED_SIDECARS {
        let dest = dir.join(name);
        if RELEASE_SHADERS.binary_search(&name).is_err()
            || !fs::symlink_metadata(&dest).is_err_and(|e| e.kind() == ErrorKind::NotFound)
            || !unlinked_metadata(&dest.with_extension("dxil")).is_some_and(|m| m.is_file())
        {
            continue;
        }
        // Publish complete bytes only, without replacing a concurrently created
        // file or link. The normal audit below reports any remaining omissions.
        if let Ok(mut file) = tempfile::NamedTempFile::new_in(dir)
            && file.write_all(bytes).is_ok()
        {
            let _ = file.persist_noclobber(dest);
        }
    }
}

pub(crate) fn repair_bundled_promoted_sidecars(config: &Config, root: &Path) {
    let bundled = root.join("shader-replace");
    if config.paths.shader_replace.as_os_str().is_empty() || config.paths.shader_replace == bundled {
        restore_promoted_sidecars(&bundled);
    }
}

// Keep the existing foreign-file cleanup separate. Damaged shipped files
// need to be restored, never offered to the user as safe to delete.
pub(crate) fn check_shader_replace(config: &Config, root: &Path) -> Check {
    if !config.paths.shader_replace.as_os_str().is_empty() {
        return shaders::check_shader_replace(config, root);
    }
    let dir = root.join("shader-replace");
    restore_promoted_sidecars(&dir);
    let mut check = shaders::check_shader_replace(config, root);
    if !dir.is_dir() || check.fix.is_some() || dir.join(".vodka-build").is_dir() {
        return check;
    }
    if check.status != Status::Ok {
        // Distinguish a missing pair from an orphaned declaration.
        if let Some(name) = RELEASE_SHADERS.iter().find(|name| {
            !name.ends_with(".dxil") && dir.join(name).is_file() && !dir.join(name).with_extension("dxil").is_file()
        }) {
            check.detail.push_str(&format!(" Orphaned sidecar {name}."));
        }
        return check;
    }
    let issue = match bundled_fingerprint(&dir) {
        Ok(hash) if hash == SHADER_PACK_SHA256 => {
            if let Some(retired) = SHIPPED_SHADERS.iter().find(|name| {
                RELEASE_SHADERS.binary_search(name).is_err() && dir.join(name).is_file()
            }) {
                check.status = Status::Warn;
                check.detail = format!("Retired shader file {retired} found. Restore shader-replace from the matching release.");
            }
            return check;
        }
        Ok(_) => "One or more files differ from the bundled shader pack.".to_owned(),
        Err(error) => format!("Cannot verify the bundled shader pack ({error})."),
    };
    check.status = Status::Bad;
    check.fix = None;
    check.detail = format!("{issue} Restore the entire shader-replace folder from the matching release.");
    check
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Ok,
    Warn,
    Bad,
    Info,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: &'static str,
    pub title: &'static str,
    pub status: Status,
    pub detail: String,
    /// Label of the button that fixes it, when it can be fixed from here.
    pub fix: Option<&'static str>,
    /// The fix asks for administrator rights (one UAC prompt).
    pub admin: bool,
    /// The fix takes effect after a restart of Windows.
    pub reboot: bool,
}

impl Check {
    pub(crate) fn new(
        id: &'static str,
        title: &'static str,
        status: Status,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            id,
            title,
            status,
            detail: detail.into(),
            fix: None,
            admin: false,
            reboot: false,
        }
    }
    pub(crate) fn fix(mut self, label: &'static str, admin: bool, reboot: bool) -> Self {
        if self.status != Status::Ok {
            self.fix = Some(label);
            self.admin = admin;
            self.reboot = reboot;
        }
        self
    }
}

/// Recommended console profile and texture detail for a card with
/// `vram_gb` GB: Series S up to 10 GB, textures two levels down up to 6 GB
/// (suggested, never forced: the Setup tab applies it on request).
pub fn recommended_preset(vram_gb: f64) -> Option<(&'static str, &'static str)> {
    if vram_gb <= 0.0 {
        None
    } else if vram_gb < 7.0 {
        Some(("series-s", "2 levels down"))
    } else if vram_gb < 11.0 {
        Some(("series-s", "default"))
    } else {
        None
    }
}

#[derive(Debug, Default)]
pub(crate) struct Facts {
    #[cfg(windows)]
    pub(crate) gpu: String,
    #[cfg(windows)]
    pub(crate) vendor: u32,
    pub(crate) vram_gb: f64,
    /// NVIDIA's driver version (e.g. 572.16), from the user-mode driver version.
    #[cfg(windows)]
    pub(crate) nvidia_driver: Option<(u32, u32)>,
    /// Hardware (non-software) adapters.
    #[cfg(windows)]
    pub(crate) adapters: usize,
    #[cfg(windows)]
    pub(crate) ram_gb: f64,
}

pub(crate) fn check_preset(facts: &Facts, console: &str, texture: &str) -> Option<Check> {
    let (want_console, want_texture) = recommended_preset(facts.vram_gb)?;
    let title = "Settings for your VRAM";
    let ok = console == want_console && (want_texture == "default" || texture == want_texture);
    let wanted = if want_texture == "default" {
        "Series S".to_owned()
    } else {
        "Series S and Texture Detail −2 levels (fixes textures staying black or blurry on 6 GB cards)".to_owned()
    };
    Some(if ok {
        Check::new(
            "preset",
            title,
            Status::Ok,
            format!(
                "Matches the recommendation for {:.0} GB: {wanted}.",
                facts.vram_gb
            ),
        )
    } else {
        Check::new(
            "preset",
            title,
            Status::Warn,
            format!("Recommended for {:.0} GB: {wanted}.", facts.vram_gb),
        )
        .fix("Apply recommended", false, false)
    })
}

/// Files of the game dump whose absence the title asserts on.
const GAME_FILES: &[(&str, &str)] = &[
    (
        "appdata0.rpf",
        "appdata0.rpf next to game_scarlett_master.exe",
    ),
    (
        "data/ttdb/graphics/ttdb_graphics.ttpf",
        "data/ttdb/graphics/ttdb_graphics.ttpf",
    ),
];

pub(crate) fn check_game_files(game_dir: &Path) -> Check {
    use crate::config::GAME_EXE;

    let title = "Game files";
    if game_dir.as_os_str().is_empty() {
        return Check::new(
            "gamefiles",
            title,
            Status::Info,
            "Choose the game folder in Settings → Folders first.",
        );
    }
    check_game_executable(&game_dir.join(GAME_EXE))
}

pub(crate) fn check_game_executable(exe: &Path) -> Check {
    use std::io::Read;
    let game_dir = exe.parent().unwrap_or(Path::new(""));
    let title = "Game files";
    let name = exe.file_name().unwrap_or_default().to_string_lossy();
    // Basic DOS header sanity check only. It does not identify supported builds.
    let mut header = [0; 64];
    if fs::File::open(exe)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_err()
        || !header.starts_with(b"MZ")
    {
        return Check::new(
            "gamefiles",
            title,
            Status::Bad,
            format!(
                "Could not read a valid header from {name}. Check the game folder and verify the executable."
            ),
        );
    }
    let missing: Vec<&str> = GAME_FILES
        .iter()
        .filter(|(p, _)| !game_dir.join(p).is_file())
        .map(|(_, l)| *l)
        .collect();
    if missing.is_empty() {
        Check::new(
            "gamefiles",
            title,
            Status::Ok,
            "The files the game checks at start are there.",
        )
    } else {
        Check::new(
            "gamefiles",
            title,
            Status::Bad,
            format!("Missing: {}. Re-copy your game dump.", missing.join(", ")),
        )
    }
}

// Setup can fall back to the launcher directory for unrelated checks. Having
// a root directory therefore says nothing about whether the runner is valid.
#[cfg(windows)]
pub(crate) fn setup_runner(exe: &Path) -> Result<&Path> {
    crate::config::validate_path("larpExe", exe)?;
    Ok(exe)
}

#[cfg(windows)]
pub(crate) fn cpu_check(reason: String) -> Check {
    Check::new("cpu", "CPU", Status::Bad, reason)
}

#[cfg(all(test, windows))]
mod tests_contract;

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn setup_runner_rejects_invalid_checks_and_fixes() {
        let temp = tempfile::tempdir().unwrap();
        let title = temp.path().join(crate::config::GAME_EXE);
        let launcher = temp.path().join("VODKA-Launcher.exe");
        let missing = temp.path().join("missing.exe");
        fs::write(&title, b"fixture").unwrap();
        fs::write(&launcher, b"fixture").unwrap();

        for exe in [
            title.as_path(),
            launcher.as_path(),
            missing.as_path(),
            Path::new("relative.exe"),
        ] {
            assert!(setup_runner(exe).is_err(), "{}", exe.display());
            for id in ["nvprofile", "gpupref"] {
                assert!(setup_fix(id, exe).is_err(), "{id}: {}", exe.display());
            }
        }
        assert!(matches!(
            setup_fix("pagefile", &title),
            Ok(SetupFix::Pagefile)
        ));
        assert!(matches!(setup_fix("hags", &title), Ok(SetupFix::Hags)));
        assert!(matches!(
            setup_fix("shaders", &title),
            Ok(SetupFix::Shaders)
        ));
    }

    #[test]
    fn setup_runner_allows_a_renamed_runner_beside_the_title() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join(crate::config::GAME_EXE), b"fixture").unwrap();
        let runner = temp.path().join("portable.EXE");
        fs::write(&runner, b"fixture").unwrap();
        let exe = runner.as_path();
        assert_eq!(setup_runner(exe).unwrap(), exe);
        assert!(matches!(setup_fix("nvprofile", exe), Ok(SetupFix::NvProfile(p)) if p == exe));
        assert!(matches!(setup_fix("gpupref", exe), Ok(SetupFix::GpuPref(p)) if p == exe));
    }

    #[test]
    fn pagefile_values_are_read() {
        assert_eq!(parse_pagefile(r"?:\pagefile.sys"), Pagefile::Managed);
        assert_eq!(parse_pagefile(r"C:\pagefile.sys 0 0"), Pagefile::Managed);
        assert_eq!(
            parse_pagefile(r"C:\pagefile.sys 16 4096"),
            Pagefile::Custom(4096)
        );
        assert_eq!(
            parse_pagefile(r"C:\pagefile.sys 1024 2048\0D:\pagefile.sys 8192 32768"),
            Pagefile::Custom(34816)
        );
        assert_eq!(parse_pagefile(""), Pagefile::None);
        // Issue #236: configured non-C: managed pagefile drive is respected instead of assuming C:.
        assert_eq!(
            managed_pagefile_drives(r"g:\pagefile.sys 0 0", None, "C:"),
            vec!["G:"]
        );
        assert_eq!(
            managed_pagefile_drives(
                r"C:\pagefile.sys 1024 2048\0G:\pagefile.sys 0 0",
                None,
                "C:"
            ),
            vec!["G:"]
        );
        assert_eq!(
            managed_pagefile_drives(r"?:\pagefile.sys", Some(r"\??\G:\pagefile.sys"), "C:"),
            vec!["G:"]
        );
        assert_eq!(
            managed_pagefile_drives(r"?:\pagefile.sys", None, "C:"),
            vec!["C:"]
        );
    }

    #[test]
    fn fixed_pagefiles_count_each_path_once_and_saturate() {
        assert_eq!(
            parse_pagefile(r"C:\pagefile.sys 2048 12288\0D:\pagefile.sys 2048 12288"),
            Pagefile::Custom(24576)
        );
        assert_eq!(
            parse_pagefile(r"C:\pagefile.sys 16 4096\0\??\c:\PAGEFILE.SYS 16 2048"),
            Pagefile::Custom(4096)
        );
        assert_eq!(
            parse_pagefile(r"D:\Page Files\one.sys 16 4096\0D:\Page Files\two.sys 16 2048"),
            Pagefile::Custom(6144)
        );
        assert_eq!(
            parse_pagefile(r"C:\pagefile.sys 16 18446744073709551615\0D:\pagefile.sys 16 4096"),
            Pagefile::Custom(u64::MAX)
        );
        assert_eq!(
            parse_pagefile(r"C:\pagefile.sys 16 4096\0D:\pagefile.sys 0 0"),
            Pagefile::Managed
        );
    }

    #[test]
    fn reg_query_output_is_parsed() {
        let data = r"C:\pagefile.sys 16 4096\0D:\pagefile.sys 0 0";
        let text = format!(
            "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\...\r\n    PagingFiles    REG_MULTI_SZ    {data}\r\n\r\n"
        );
        assert_eq!(parse_reg_value(&text, "PagingFiles").as_deref(), Some(data));
    }

    #[test]
    fn gpu_preference_matches_whole_fields_and_preserves_other_settings() {
        let current = "AutoHDREnable=1;GpuPreference=1;Other=ゲーム;GpuPreference=1;";
        let updated = high_performance_value(current);
        assert_eq!(updated, "GpuPreference=2;AutoHDREnable=1;Other=ゲーム;");
        assert_eq!(high_performance_value(&updated), updated);
        assert_eq!(high_performance_value(""), "GpuPreference=2;");
        for value in [updated.as_str(), "Other=1;gpupreference=2"] {
            let check = gpu_pref_check(Some(value));
            assert_eq!((check.status, check.fix), (Status::Ok, None));
        }
        for value in ["", current, "GpuPreference=20;", "OtherGpuPreference=2;"] {
            let check = gpu_pref_check(Some(value));
            assert_eq!(
                (check.status, check.fix),
                (Status::Warn, Some("Use High performance GPU"))
            );
        }
        let unreadable = gpu_pref_check(None);
        assert_eq!((unreadable.status, unreadable.fix), (Status::Info, None));
    }

    #[test]
    fn only_explicitly_disabled_hags_offers_an_admin_fix() {
        let on = hags_check(Some(2));
        assert_eq!((on.status, on.fix), (Status::Ok, None));
        let off = hags_check(Some(1));
        assert_eq!((off.status, off.fix), (Status::Warn, Some("Turn on")));
        assert!(off.admin && off.reboot);
        for mode in [None, Some(0), Some(3)] {
            let unknown = hags_check(mode);
            assert_eq!((unknown.status, unknown.fix), (Status::Info, None));
            assert!(!unknown.admin && !unknown.reboot);
        }
    }

    #[test]
    fn radeon_does_not_offer_nvidia_fixes() {
        let facts = Facts {
            vendor: 0x1002,
            gpu: "AMD Radeon".into(),
            vram_gb: 12.,
            ..Facts::default()
        };
        let check = check_gpu(&facts);
        assert_eq!(check.status, Status::Info);
        assert!(check.fix.is_none());
        assert!(check_driver(&facts).is_none());
    }

    #[test]
    fn nvidia_versions_come_from_the_umd_version() {
        // 32.0.15.7216
        let umd = (32u64 << 48) | (15 << 16) | 7216;
        assert_eq!(nvidia_version(umd), (572, 16));
        // 32.0.16.2147 → 621.47
        assert_eq!(nvidia_version((32u64 << 48) | (16 << 16) | 2147), (621, 47));
    }

    #[test]
    fn a_turned_off_pagefile_is_read_as_off() {
        // With "No paging file" on every drive PagingFiles is an empty
        // REG_MULTI_SZ, and `reg query` prints no data after the type.
        let text =
            "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\...\r\n    PagingFiles    REG_MULTI_SZ    \r\n\r\n";
        let data = parse_reg_value(text, "PagingFiles");
        assert_eq!(data.as_deref(), Some(""));
        assert_eq!(parse_pagefile(&data.unwrap()), Pagefile::None);
        // Another value that only starts with the name is not it.
        assert_eq!(
            parse_reg_value("    PagingFilesOld    REG_SZ    x\r\n", "PagingFiles"),
            None
        );
        assert_eq!(
            parse_reg_value(
                "ERROR: The system was unable to find the specified registry key or value.\r\n",
                "PagingFiles"
            ),
            None
        );
    }
}

#[cfg(test)]
mod shared_tests {
    use super::*;

    #[test]
    #[ignore = "requires the compiled shader pack built with the release DXC"]
    fn legacy_updater_repairs_the_release_pack_but_cannot_mask_damaged_dxil() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shader-replace");
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("shader-replace");
        fs::create_dir_all(dir.join("nvidia-od")).unwrap();
        let mut config = Config::default();
        config.paths.shader_replace.clear();
        let mut skipped = Vec::new();
        for name in RELEASE_SHADERS.iter().copied().chain([SHADOW_OD]) {
            if matches!(name.rsplit('.').next(), Some("dxil" | "views" | "interface")) {
                fs::copy(source.join(name), dir.join(name)).unwrap();
            } else {
                skipped.push(name);
            }
        }
        assert_eq!(skipped.len(), 16);
        assert_eq!(shaders::check_shader_replace(&config, temp.path()).status, Status::Warn);
        let check = check_shader_replace(&config, temp.path());
        assert_eq!(check.status, Status::Ok, "{}", check.detail);
        assert_eq!(bundled_fingerprint(&dir).unwrap(), SHADER_PACK_SHA256);

        for name in &skipped {
            fs::remove_file(dir.join(name)).unwrap();
        }
        let shader = dir.join("2dc364df5d3278b8.compute.dxil");
        fs::write(&shader, b"tampered").unwrap();
        let check = check_shader_replace(&config, temp.path());
        assert_eq!(check.status, Status::Bad);
        assert!(check.detail.contains("differ") && check.fix.is_none());
        assert_eq!(fs::read(shader).unwrap(), b"tampered");
        assert_ne!(bundled_fingerprint(&dir).unwrap(), SHADER_PACK_SHA256);
    }

    #[test]
    fn legacy_updater_repairs_only_missing_paired_bundled_sidecars() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("shader-replace");
        fs::create_dir(&dir).unwrap();
        let mut config = Config::default();
        config.paths.shader_replace = dir.clone();
        let shader = dir.join("2dc364df5d3278b8.compute.dxil");
        let existing = shader.with_extension("cbvs");
        fs::write(&shader, b"shader").unwrap();
        fs::write(&existing, b"keep").unwrap();
        check_shader_replace(&config, temp.path());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);

        config.paths.shader_replace.clear();
        let check = check_shader_replace(&config, temp.path());
        assert_eq!(check.status, Status::Warn);
        assert_eq!(fs::read(&existing).unwrap(), b"keep");
        assert_eq!(fs::read(&shader).unwrap(), b"shader");
        for ext in ["srvs", "tsrvs", "tuavs"] {
            assert!(shader.with_extension(ext).is_file());
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 5);
    }

    #[test]
    #[cfg_attr(windows, ignore = "requires permission to create symbolic links")]
    fn legacy_updater_never_follows_linked_pack_or_shader_paths() {
        #[cfg(unix)]
        use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
        #[cfg(windows)]
        use std::os::windows::fs::{symlink_dir, symlink_file};

        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("shader-replace");
        let other = temp.path().join("other");
        fs::create_dir(&other).unwrap();
        let shader = "2dc364df5d3278b8.compute.dxil";
        fs::write(other.join(shader), b"shader").unwrap();
        symlink_dir(&other, &dir).unwrap();
        restore_promoted_sidecars(&dir);
        assert_eq!(fs::read_dir(&other).unwrap().count(), 1);

        let real = temp.path().join("real");
        fs::create_dir(&real).unwrap();
        symlink_file(other.join(shader), real.join(shader)).unwrap();
        restore_promoted_sidecars(&real);
        assert_eq!(fs::read_dir(&real).unwrap().count(), 1);
        fs::remove_file(real.join(shader)).unwrap();
        fs::write(real.join(shader), b"shader").unwrap();
        let missing = other.join("missing");
        let sidecar = real.join(shader).with_extension("cbvs");
        symlink_file(&missing, &sidecar).unwrap();
        restore_promoted_sidecars(&real);
        assert_eq!(fs::read_link(sidecar).unwrap(), missing);
        assert!(!missing.exists());
        assert!(real.join(shader).with_extension("srvs").is_file());
    }

    #[test]
    fn fingerprint_binds_names_and_bytes_and_requires_every_member() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let names = ["0123456789abcdef.compute.dxil", "0123456789abcdef.compute.srvs"];
        fs::write(dir.join(names[0]), b"shader").unwrap();
        assert!(shader_fingerprint(dir, &names).is_err());
        fs::write(dir.join(names[1]), b"shift 7").unwrap();
        let expected = shader_fingerprint(dir, &names).unwrap();
        fs::write(dir.join(names[1]), b"shift 6").unwrap();
        assert_ne!(shader_fingerprint(dir, &names).unwrap(), expected);
        fs::write(dir.join(names[1]), b"shift 7").unwrap();
        fs::write(dir.join(names[0]), b"SHADER").unwrap();
        assert_ne!(shader_fingerprint(dir, &names).unwrap(), expected);
        fs::write(dir.join(names[0]), b"").unwrap();
        assert!(shader_fingerprint(dir, &names).is_err());
    }

    #[test]
    fn bundled_integrity_errors_never_offer_cleanup_or_restrict_custom_packs() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("shader-replace");
        fs::create_dir_all(dir.join("nvidia-od")).unwrap();
        let mut config = Config::default();
        config.paths.shader_replace.clear();
        for name in RELEASE_SHADERS.iter().copied().chain([SHADOW_OD]) {
            fs::write(dir.join(name), b"fixture").unwrap();
        }
        let check = check_shader_replace(&config, temp.path());
        assert_eq!(check.status, Status::Bad);
        assert!(check.fix.is_none() && check.detail.contains("differ"));
        fs::remove_file(dir.join(SHADOW_OD)).unwrap();
        assert!(check_shader_replace(&config, temp.path()).detail.contains(SHADOW_OD));
        fs::remove_file(dir.join("2dc364df5d3278b8.compute.dxil")).unwrap();
        let check = check_shader_replace(&config, temp.path());
        assert!(check.detail.contains("Orphaned") && check.fix.is_none());
        config.paths.shader_replace = dir;
        assert_eq!(check_shader_replace(&config, temp.path()).status, Status::Ok);
    }

    #[test]
    #[ignore = "requires the compiled shader pack built with the release DXC"]
    fn bundled_shader_fingerprint() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shader-replace");
        assert_eq!(bundled_fingerprint(&dir).unwrap(), SHADER_PACK_SHA256);
    }

    #[test]
    fn presets_follow_vram() {
        assert_eq!(recommended_preset(5.9), Some(("series-s", "2 levels down")));
        assert_eq!(recommended_preset(8.0), Some(("series-s", "default")));
        assert_eq!(recommended_preset(10.0), Some(("series-s", "default")));
        assert_eq!(recommended_preset(12.0), None);
        assert_eq!(recommended_preset(0.0), None);
    }

    #[test]
    fn game_files_require_a_readable_dos_header_and_the_startup_files() {
        assert_eq!(check_game_files(Path::new("")).status, Status::Info);
        let temp = tempfile::tempdir().unwrap();
        for (relative, _) in GAME_FILES {
            let file = temp.path().join(relative);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"fixture").unwrap();
        }
        let exe = temp.path().join(crate::config::GAME_EXE);
        assert_eq!(check_game_files(temp.path()).status, Status::Bad);
        for invalid in [b"".as_slice(), b"MZ", &[0; 64]] {
            fs::write(&exe, invalid).unwrap();
            assert_eq!(check_game_files(temp.path()).status, Status::Bad);
        }
        let mut header = [0; 64];
        header[..2].copy_from_slice(b"MZ");
        fs::write(exe, header).unwrap();
        assert_eq!(check_game_files(temp.path()).status, Status::Ok);
        fs::remove_file(temp.path().join(GAME_FILES[0].0)).unwrap();
        let missing = check_game_files(temp.path());
        assert_eq!(missing.status, Status::Bad);
        assert!(missing.detail.contains(GAME_FILES[0].1));
    }
}
