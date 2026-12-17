//! Checked release manifest generation, adapted from ka1qux / Clancy.
//! Each fixture is isolated from device selection and from every other fixture.
use crate::translate::digests::{self, Inventory, sidecar};
use anyhow::{Context, Result, ensure};
use larp_gpu::TranslationProfile;
use larp_shader::emit::{
    self,
    key::{self, Covered, Expected, Manifest, hex},
};
use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn check_environment(release: bool, diagnostics: bool, present: impl Fn(&str) -> bool) -> Result<()> {
    ensure!(
        release && !diagnostics,
        "requires a release host build without diagnostics"
    );
    for name in larp_shader::SWITCHES
        .iter()
        .chain(key::LATER_SWITCHES)
        .chain(key::EMULATION)
    {
        ensure!(!present(name), "unexpected translator control {name}");
    }
    Ok(())
}
fn release_environment() -> Result<()> {
    check_environment(key::release_build(), cfg!(feature = "diagnostics"), |n| {
        std::env::var_os(n).is_some()
    })
}
fn checked_equal(rows: &str, facts: &str, other: &str, other_facts: &str) -> Result<()> {
    ensure!(!rows.is_empty() && rows == other, "different translation inventories");
    ensure!(!facts.is_empty() && facts == other_facts, "different translation facts");
    Ok(())
}

pub(crate) fn check_profile(paths: &[PathBuf], profile: &str, jobs: usize, scratch: &Path) -> Result<Inventory> {
    release_environment()?;
    ensure!(jobs > 0 && !paths.is_empty(), "missing paths or zero jobs");
    digests::publish(profile)?;
    let single = digests::collect(paths, true, 1)?;
    let many = digests::collect(paths, true, jobs.max(2))?;
    let rows = single.tsv();
    let facts = single.facts();
    checked_equal(&rows, &facts, &many.tsv(), &many.facts())?;
    fs::create_dir_all(scratch)?;
    let out = scratch.join(format!("{profile}.tsv"));
    let child = sidecar(&out, ".child");
    let status = Command::new(std::env::current_exe()?)
        .args(["translate", "--profile", profile, "--validate", "--digests"])
        .arg(&child)
        .arg("--jobs")
        .arg(jobs.max(2).to_string())
        .arg("--")
        .args(paths)
        .status()?;
    ensure!(status.success(), "independent measurement failed for {profile}");
    checked_equal(
        &rows,
        &facts,
        &fs::read_to_string(&child)?,
        &fs::read_to_string(sidecar(&child, ".facts"))?,
    )?;
    let stamp = format!("sources={}", key::SOURCES_DIGEST);
    ensure!(
        fs::read_to_string(sidecar(&child, ".meta"))?
            .lines()
            .any(|line| line == stamp),
        "child source mismatch"
    );
    single.write(&out)?;
    pack_rows(&rows)?;
    require_stage_coverage(&single)?;
    let settings = emit::effective_settings();
    ensure!(!settings.custom(), "unexpected translation override");
    fs::write(
        sidecar(&out, ".settings"),
        format!("{}\n{}", key::SOURCES_DIGEST, settings.text()),
    )?;
    Ok(single)
}

fn require_stage_coverage(inventory: &Inventory) -> Result<()> {
    use digests::{Form, Validation};
    use larp_shader::HwStage;
    // A targeted measurement may contain one shader. A release table must
    // demonstrate at least one validated base shader in every supported stage.
    for stage in [HwStage::Vs, HwStage::Ps, HwStage::Cs, HwStage::Ms] {
        ensure!(
            inventory.rows.iter().any(|row| {
                row.stage == Some(stage) && row.form == Form::Base && row.validation == Validation::Pass
            }),
            "missing validated {stage:?} coverage"
        );
    }
    Ok(())
}

type Population = Vec<([u8; 32], String)>;

// Parse the checked inventory independently. Only the full VSH5 body words
// of promoted translations belong in the release table.
fn pack_rows(tsv: &str) -> Result<(Population, String)> {
    ensure!(
        tsv.ends_with('\n') && tsv.is_ascii() && !tsv.contains('\r'),
        "noncanonical inventory"
    );
    let mut lines = tsv.lines();
    let mut programs = Vec::<([u8; 32], String)>::new();
    let mut text = String::new();
    let mut successes = 0;
    while let Some(first) = lines.next() {
        let mut first_fields = first.split('\t');
        let id = first_fields.next().unwrap();
        let full = first_fields.next().context("missing full ID")?;
        let hash = key::unhex::<32>(full).map_err(anyhow::Error::msg)?;
        ensure!(
            id == &full[..16]
                && programs
                    .last()
                    .is_none_or(|(last, _)| key::short(last) < key::short(&hash)),
            "duplicate or mismatched ID {id}"
        );
        let stage = first_fields.next().context("missing stage")?;
        let forms: &[&str] = match stage {
            "ps" => &["base", "quad", "base-lean", "quad-lean"],
            "vs" | "cs" | "ms" => &["base", "base-lean"],
            "-" => &["base"],
            _ => anyhow::bail!("unknown stage {stage}"),
        };
        programs.push((hash, stage.into()));
        text.push_str(id);
        for (i, form) in forms.iter().enumerate() {
            let line = if i == 0 {
                first
            } else {
                lines.next().context("missing translation form")?
            };
            let fields: Vec<_> = line.split('\t').collect();
            ensure!(
                fields.len() == 10 && fields[..4] == [id, full, stage, *form] && matches!(fields[9], "0" | "1"),
                "invalid form for {id}"
            );
            let value = match fields[4] {
                "ok" => {
                    ensure!(stage != "-" && fields[8] == "pass", "unvalidated translation {id}");
                    for hash in &fields[5..7] {
                        key::unhex::<32>(hash).map_err(anyhow::Error::msg)?;
                    }
                    let d = key::unhex::<8>(fields[7]).map_err(anyhow::Error::msg)?;
                    ensure!(u64::from_be_bytes(d) > 1, "reserved digest {id}");
                    successes += 1;
                    fields[7]
                }
                "unsupported" => {
                    ensure!(fields[5..9] == ["-", "-", "-", "na"], "invalid error {id}");
                    "E"
                }
                status => anyhow::bail!("unreviewed {status} for {id}"),
            };
            if !form.ends_with("-lean") {
                write!(text, " {value}")?
            }
        }
        writeln!(text, " # {full}")?;
    }
    ensure!(successes > 0, "no successful translations");
    Ok((programs, text))
}

fn unique_directory(parent: &Path) -> Result<PathBuf> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let dir = parent.join(format!("vodka-manifest-{}-{nonce}", std::process::id()));
    fs::create_dir(&dir)?;
    Ok(dir)
}

fn publish_set(out: &Path, header: &str, files: &[String]) -> Result<()> {
    let (manifest, _, _) = key::assemble(header, files).map_err(anyhow::Error::msg)?;
    fs::create_dir_all(out)?;
    let staging = unique_directory(out)?;
    let mut names = Vec::new();
    for (name, data) in key::PROFILES.iter().zip(files) {
        let file = format!("{name}.digests");
        fs::write(staging.join(&file), data)?;
        names.push(file);
    }
    fs::write(staging.join("manifest.txt"), &manifest)?;
    key::read_directory(&staging).map_err(anyhow::Error::msg)?;
    names.push("manifest.txt".into());
    for name in names {
        fs::rename(staging.join(&name), out.join(name))?
    }
    fs::remove_dir(staging)?;
    let (written, _, _) = key::read_directory(out).map_err(anyhow::Error::msg)?;
    ensure!(written == manifest, "another writer changed the translation table");
    Ok(())
}

pub(crate) fn run(paths: Vec<PathBuf>, out: PathBuf, check: bool, jobs: Option<usize>) -> Result<()> {
    ensure!(check, "shader-manifest requires --check");
    release_environment()?;
    let jobs = jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, usize::from));
    ensure!(jobs > 0, "jobs must be positive");
    let paths = crate::default_paths(paths)?;
    let scratch = unique_directory(&std::env::temp_dir())?;
    eprintln!("checked inventories: {}", scratch.display());
    let mut header = format!("format {}\nsources {}\n", key::MANIFEST_FORMAT, key::SOURCES_DIGEST);
    let mut population = None;
    let mut files = Vec::new();
    let exe = std::env::current_exe()?;
    let worker_jobs = (jobs / TranslationProfile::ALL.len()).max(2);
    let mut children = Vec::with_capacity(TranslationProfile::ALL.len());
    for profile in TranslationProfile::ALL {
        let name = profile.name();
        match Command::new(&exe)
            .args(["shader-manifest", "--check", "--worker", name, "--jobs"])
            .arg(worker_jobs.to_string())
            .arg("--out")
            .arg(&scratch)
            .arg("--")
            .args(&paths)
            .spawn()
        {
            Ok(child) => children.push((name, child)),
            Err(err) => {
                for (_, mut child) in children {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return Err(err).with_context(|| format!("spawning worker for {name}"));
            }
        }
    }
    let mut failed = None;
    for (name, mut child) in children {
        match child.wait() {
            Ok(status) if status.success() => {}
            Ok(_) if failed.is_none() => failed = Some(anyhow::anyhow!("profile check failed for {name}")),
            Ok(_) => {}
            Err(err) if failed.is_none() => {
                failed = Some(anyhow::Error::new(err).context(format!("waiting for worker {name}")))
            }
            Err(_) => {}
        }
    }
    if let Some(err) = failed {
        return Err(err);
    }
    for profile in TranslationProfile::ALL {
        let name = profile.name();
        let path = scratch.join(format!("{name}.tsv"));
        let settings = fs::read_to_string(sidecar(&path, ".settings"))?;
        let (sources, text) = settings.split_once('\n').context("missing settings")?;
        ensure!(sources == key::SOURCES_DIGEST, "worker source mismatch");
        let sig = hex(&key::hash_text(text)[..16]);
        writeln!(header, "profile {name} {sig} {text}")?;
        let (current, rows) = pack_rows(&fs::read_to_string(&path)?)?;
        let facts = fs::read_to_string(sidecar(&path, ".facts"))?;
        let corpus = facts
            .lines()
            .find_map(|line| line.strip_prefix("corpus="))
            .context("missing corpus hash")?;
        let current = (current, corpus.to_owned());
        if let Some(previous) = &population {
            ensure!(previous == &current, "unequal profile populations")
        } else {
            population = Some(current)
        }
        files.push(rows);
    }
    let (programs, _) = population.context("missing profiles")?;
    writeln!(header, "programs {}", programs.len())?;
    publish_set(&out, &header, &files)
}

fn compare(old: &Manifest, new: &Manifest) -> bool {
    if old.sources != new.sources {
        println!("sources {} -> {}", old.sources, new.sources)
    }
    let all: BTreeSet<_> = old.ids().iter().chain(new.ids()).collect();
    for (p, (a, b)) in old.profiles.iter().zip(&new.profiles).enumerate() {
        if a != b {
            println!("{} signature {} -> {}", a.name, hex(&a.signature), hex(&b.signature))
        }
        for id in &all {
            for form in [Covered::Base, Covered::Quad] {
                let left = old.expected(p as u16, id, form);
                let right = new.expected(p as u16, id, form);
                if left != right {
                    let change = match (left, right) {
                        (None, _) => "added",
                        (_, None) => "removed",
                        (Some(Expected::TranslationError), _) | (_, Some(Expected::TranslationError)) => "status",
                        _ => "changed",
                    };
                    println!("{} {} {form:?} {change} {left:?} -> {right:?}", a.name, hex(*id));
                }
            }
        }
    }
    old == new
}

pub(crate) fn key(diff: Option<PathBuf>, require_equal: bool) -> Result<()> {
    let table = key::manifest().context("missing or invalid embedded translation manifest")?;
    ensure!(
        table.sources == key::SOURCES_DIGEST,
        "stale embedded translation manifest"
    );
    if let Some(dir) = diff {
        let (text, packed, ids) = key::read_directory(&dir).map_err(anyhow::Error::msg)?;
        let previous = Manifest::parse(&text, &packed, &ids).map_err(anyhow::Error::msg)?;
        let equal = compare(&previous, table);
        ensure!(!require_equal || equal, "manifest comparison failed");
        if !equal {
            return Ok(());
        }
    }
    println!(
        "key manifest {} profiles {} programs {}",
        &table.sources[..16],
        key::PROFILES.join(","),
        table.programs
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows() -> String {
        let id = "12".repeat(32);
        ["base", "quad", "base-lean", "quad-lean"]
            .iter()
            .enumerate()
            .map(|(i, form)| {
                format!(
                    "{}\t{id}\tps\t{form}\tok\t{id}\t{id}\t{:016x}\tpass\t0\n",
                    &id[..16],
                    i + 2
                )
            })
            .collect()
    }

    #[test]
    fn digests_text_round_trips_and_packs() {
        let (ids, text) = pack_rows(&rows()).unwrap();
        assert_eq!(ids.len(), 1);
        let parsed = key::parse_rows(&text).unwrap();
        assert_eq!(parsed[0].base, Expected::Digest(2));
        assert_eq!(parsed[0].quad, Some(Expected::Digest(3)));
        let mut header = format!("format 1\nsources {}\n", key::SOURCES_DIGEST);
        for (index, name) in key::PROFILES.iter().enumerate() {
            let mut settings = emit::effective_settings();
            settings.float_bits = index as u32;
            writeln!(
                header,
                "profile {name} {} {}",
                hex(&emit::signature_of(&settings)),
                settings.text()
            )
            .unwrap();
        }
        header.push_str("programs 1\n");
        let dir = unique_directory(&std::env::temp_dir()).unwrap();
        assert!(key::read_directory(&dir).is_err());
        let files = vec![text; 5];
        publish_set(&dir, &header, &files).unwrap();
        publish_set(&dir, &header, &files).unwrap();
        let (text, packed, ids) = key::read_directory(&dir).unwrap();
        let table = Manifest::parse(&text, &packed, &ids).unwrap();
        assert!(compare(&table, &table));
        fs::remove_file(dir.join("amd.digests")).unwrap();
        assert!(key::read_directory(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn duplicate_program_id_bails() {
        assert!(pack_rows(&rows().repeat(2)).is_err());
        assert!(pack_rows("").is_err());
        assert!(pack_rows(&rows().replace("base-lean", "quad-lean")).is_err());
        for bad in ["fail", "off", "na"] {
            assert!(pack_rows(&rows().replace("pass", bad)).is_err())
        }
        for status in ["skipped", "isa", "malformed", "panic", "unsupported"] {
            assert!(pack_rows(&rows().replace("\tok\t", &format!("\t{status}\t"))).is_err())
        }
    }

    #[test]
    fn refuses_translator_environment() {
        for name in larp_shader::SWITCHES
            .iter()
            .chain(key::LATER_SWITCHES)
            .chain(key::EMULATION)
        {
            assert!(check_environment(true, false, |n| n == *name).is_err(), "{name}");
        }
        assert!(check_environment(true, false, |n| n == "LARP_ASYNC_CLOSE").is_ok());
    }
    #[test]
    fn refuses_diagnostics_build() {
        assert!(check_environment(true, true, |_| false).is_err());
        assert!(check_environment(false, false, |_| false).is_err());
    }
    #[test]
    fn check_child_mismatch_bails() {
        assert!(checked_equal("a", "f", "b", "f").is_err());
        assert!(checked_equal("a", "f", "a", "g").is_err());
        assert!(checked_equal("", "f", "", "f").is_err());
    }
    #[test]
    fn digests_deterministic_across_jobs() {
        const CHILD: &str = "TEST_INVENTORY_WORKER";
        if std::env::var_os(CHILD).is_none() {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            for name in larp_shader::SWITCHES
                .iter()
                .chain(key::LATER_SWITCHES)
                .chain(key::EMULATION)
            {
                cmd.env_remove(name);
            }
            let result = cmd
                .args(["--exact", "shader_manifest::tests::digests_deterministic_across_jobs"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success() && stdout.contains("1 passed"), "{stdout}");
            return;
        }
        digests::publish("amd").unwrap();
        let a=key::unhex::<172>("445842430000000000000000000000000000000001000000ac00000001000000240000004458494c800000000000000000000000000000000000000000000000000000005844415401000000240000000d0000003000000050000000584243480300000038000000000000001401000000000000789c730b0ef66564646060616400033608c5f07edfda7ba460a83638c0259e016340ed6341925340574c2300b21a863141e37e00d8763027").unwrap();
        let mut b = a;
        b[4] = 1;
        let dir = unique_directory(&std::env::temp_dir()).unwrap();
        let file = dir.join("synthetic.bin");
        fs::write(&file, [a, b, a, b].concat()).unwrap();
        let measure = |n| digests::collect(std::slice::from_ref(&file), false, n);
        let single = measure(1).unwrap();
        let many = measure(4).unwrap();
        assert_eq!(single.rows.len(), 4);
        assert!(require_stage_coverage(&single).is_err());
        assert_eq!(single.meta.facts["duplicates"], "2");
        checked_equal(&single.tsv(), &single.facts(), &many.tsv(), &many.facts()).unwrap();
        fs::write(&file, b"SGD5").unwrap();
        assert!(measure(1).is_err());
        fs::remove_dir_all(dir).unwrap();
        assert!(measure(1).is_err());
    }
}
