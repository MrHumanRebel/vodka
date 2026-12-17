//! Independent observations of original, unstripped translations. The manifest
//! framework is adapted from ka1qux / Clancy. No cache, device or replacements.
use super::{lock, pool};
use crate::shader::{MAX_FILE, Source, sources};
use anyhow::{Context, Result, ensure};
use larp_shader::{
    HwStage, ShaderError,
    emit::{self, validator::Validator},
};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

static FIXTURE: OnceLock<(String, u32, u32, bool)> = OnceLock::new();

pub(crate) fn publish(profile: &str) -> Result<()> {
    let selected = larp_gpu::TranslationProfile::parse(profile).context("unknown translation profile")?;
    for name in emit::key::EMULATION {
        ensure!(std::env::var_os(name).is_none(), "unexpected {name}");
    }
    larp_gpu::stand_in_for(selected).map_err(anyhow::Error::msg)?;
    let f = selected.fixture();
    FIXTURE
        .set((profile.into(), f.vendor_id, f.device_id, f.wine))
        .map_err(|_| anyhow::anyhow!("profile already selected"))?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Form {
    Base,
    Quad,
    BaseLean,
    QuadLean,
}
impl Form {
    fn name(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Quad => "quad",
            Self::BaseLean => "base-lean",
            Self::QuadLean => "quad-lean",
        }
    }
    fn for_stage(stage: Option<HwStage>) -> &'static [Self] {
        match stage {
            Some(HwStage::Ps) => &[Self::Base, Self::Quad, Self::BaseLean, Self::QuadLean],
            Some(_) => &[Self::Base, Self::BaseLean],
            None => &[Self::Base],
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Ok,
    NotDxbc,
    Malformed,
    Isa,
    Unsupported,
}
impl From<ShaderError> for Status {
    fn from(error: ShaderError) -> Self {
        match error {
            ShaderError::NotDxbc => Self::NotDxbc,
            ShaderError::Malformed(_) => Self::Malformed,
            ShaderError::Isa { .. } => Self::Isa,
            ShaderError::Unsupported { .. } => Self::Unsupported,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Validation {
    Pass,
    Fail,
    Off,
    Na,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Observation {
    pub full: [u8; 32],
    pub stage: Option<HwStage>,
    pub form: Form,
    pub status: Status,
    pub dxil: Option<[u8; 32]>,
    pub abi: Option<[u8; 32]>,
    pub body: Option<u64>,
    pub validation: Validation,
    pub live_fallback: bool,
}
#[derive(Default)]
pub(crate) struct Metadata {
    pub facts: BTreeMap<String, String>,
    pub details: BTreeMap<String, String>,
}
pub(crate) struct Inventory {
    pub rows: Vec<Observation>,
    pub meta: Metadata,
}

fn hex(full: [u8; 32]) -> String {
    blake3::Hash::from_bytes(full).to_hex().to_string()
}
fn lines(map: &BTreeMap<String, String>) -> String {
    map.iter()
        .map(|(k, v)| format!("{}={}\n", k.escape_default(), v.escape_default()))
        .collect()
}
pub(crate) fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}
impl Inventory {
    pub fn tsv(&self) -> String {
        let mut out = String::new();
        for r in &self.rows {
            let full = hex(r.full);
            let stage = r.stage.map(|s| format!("{s:?}").to_lowercase()).unwrap_or("-".into());
            let hash = |h: Option<[u8; 32]>| h.map(hex).unwrap_or("-".into());
            writeln!(
                out,
                "{}\t{full}\t{stage}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                &full[..16],
                r.form.name(),
                format!("{:?}", r.status).to_lowercase(),
                hash(r.dxil),
                hash(r.abi),
                r.body.map(|h| format!("{h:016x}")).unwrap_or("-".into()),
                format!("{:?}", r.validation).to_lowercase(),
                u8::from(r.live_fallback)
            )
            .unwrap();
        }
        out
    }
    pub fn facts(&self) -> String {
        lines(&self.meta.facts)
    }
    pub fn write(&self, out: &Path) -> Result<()> {
        std::fs::write(sidecar(out, ".facts"), self.facts())?;
        std::fs::write(sidecar(out, ".meta"), lines(&self.meta.details))?;
        std::fs::write(out, self.tsv())?;
        Ok(())
    }
}

fn validate_copy(dxil: &[u8], validate: impl FnOnce(&mut [u8]) -> Result<(), String>) -> Result<(), String> {
    validate(&mut dxil.to_vec())
}

fn observe(
    c: &[u8],
    full: [u8; 32],
    validator: &mut Option<Validator>,
    details: &mut BTreeMap<String, String>,
) -> Vec<Observation> {
    let stage = emit::translation_stage(c).ok();
    Form::for_stage(stage)
        .iter()
        .map(|&form| {
            let _ = emit::live_quads_fell_back();
            let translate = || match form {
                Form::Quad | Form::QuadLean => emit::translate_quad_masked(c),
                _ => emit::translate(c),
            };
            let shader = emit::with_postfx_strips(emit::Strips::default(), || match form {
                Form::BaseLean | Form::QuadLean => emit::with_promote_cbvs_disabled(translate),
                _ => translate(),
            });
            let live_fallback = emit::live_quads_fell_back().is_some();
            let mut row = Observation {
                full,
                stage,
                form,
                status: Status::Ok,
                dxil: None,
                abi: None,
                body: None,
                validation: Validation::Na,
                live_fallback,
            };
            match shader {
                Ok(shader) => {
                    row.dxil = Some(*blake3::hash(&shader.dxil).as_bytes());
                    row.abi = Some(larp_gpu::shader_cache::abi_digest(&shader));
                    row.body = Some(larp_gpu::shader_cache::body_digest(&shader));
                    row.validation = match validator {
                        None => Validation::Off,
                        Some(v) => match validate_copy(&shader.dxil, |bytes| v.validate(bytes)) {
                            Ok(()) => Validation::Pass,
                            Err(error) => {
                                details.insert(format!("{}.{}", hex(full), form.name()), error);
                                Validation::Fail
                            }
                        },
                    };
                }
                Err(e) => {
                    details.insert(format!("{}.{}", hex(full), form.name()), e.to_string());
                    row.status = e.into();
                }
            }
            row
        })
        .collect()
}

fn file_hash(path: &Path) -> Result<String> {
    let mut h = blake3::Hasher::new();
    h.update_reader(std::fs::File::open(path)?)?;
    Ok(h.finalize().to_hex().to_string())
}

pub(crate) fn collect(paths: &[PathBuf], validate: bool, jobs: usize) -> Result<Inventory> {
    ensure!(jobs > 0, "jobs must be positive");
    let (profile, vendor, device, wine) = FIXTURE.get().context("missing profile")?;
    let dll = validate
        .then(|| Validator::default_path().context("set LARP_DXIL to the validator DLL"))
        .transpose()?;
    // Fingerprint before loading the validator. Refuse a changed DLL after measurement.
    let validator_hash = dll.as_deref().map(file_hash).transpose()?.unwrap_or_default();
    let mut rows = Vec::new();
    let mut meta = Metadata::default();
    let counts = Mutex::new(BTreeMap::<[u8; 32], u64>::new());
    let mut files = 0;
    for root in paths {
        for entry in walkdir::WalkDir::new(root).sort_by_file_name() {
            let entry = entry?;
            if entry.file_type().is_dir() {
                continue;
            }
            let path = entry.path();
            ensure!(
                entry.file_type().is_file() && entry.metadata()?.len() <= MAX_FILE,
                "unsupported or oversized input {}",
                path.display()
            );
            let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
            files += 1;
            let inputs = sources(&data);
            if larp_game::sgd5::is_sgd5(&data) {
                let n = inputs.iter().filter(|s| matches!(s, Source::Packed(_))).count();
                ensure!(
                    n == larp_game::sgd5::record_headers(&data).count() && (n > 0 || !data.starts_with(b"SGD5")),
                    "damaged archive {}",
                    path.display()
                );
            }
            if inputs.is_empty() {
                ensure!(
                    path != root && !data.starts_with(b"DXBC"),
                    "no valid records in {}",
                    path.display()
                );
                continue;
            }
            let next = AtomicUsize::new(0);
            let results = Mutex::new(Vec::new());
            pool::<()>(jobs.min(inputs.len()), None, |_| {
                let mut validator = validate
                    .then(|| Validator::load(dll.as_deref()))
                    .transpose()
                    .map_err(anyhow::Error::msg)?;
                let mut batch = Vec::new();
                let mut details = BTreeMap::new();
                while let Some(input) = inputs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let c = input
                        .bytes()
                        .with_context(|| format!("corrupt record {}{}", path.display(), input.label()))?;
                    let full = *blake3::hash(&c).as_bytes();
                    {
                        let mut seen = lock(&counts);
                        let n = seen.entry(full).or_default();
                        *n += 1;
                        if *n > 1 {
                            continue;
                        }
                    }
                    let observed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        observe(&c, full, &mut validator, &mut details)
                    }))
                    .map_err(|_| anyhow::anyhow!("translator panic for {}", hex(full)))?;
                    batch.extend(observed);
                }
                lock(&results).push((batch, details));
                Ok(())
            })?;
            for (batch, details) in results.into_inner().unwrap() {
                rows.extend(batch);
                meta.details.extend(details)
            }
        }
    }
    ensure!(!rows.is_empty(), "empty inventory");
    rows.sort_unstable_by_key(|r| (r.full, r.form));
    let counts = counts.into_inner().unwrap();
    let mut corpus = blake3::Hasher::new();
    let mut previous = None;
    for (full, n) in &counts {
        ensure!(previous != Some(&full[..8]), "ambiguous program ID {}", hex(*full));
        previous = Some(&full[..8]);
        corpus.update(full);
        corpus.update(&n.to_le_bytes());
    }
    let occurrences = counts.values().sum::<u64>();
    let mut environment = blake3::Hasher::new();
    for name in larp_shader::SWITCHES.iter().chain(emit::key::LATER_SWITCHES) {
        if let Some(value) = std::env::var_os(name) {
            environment.update(name.as_bytes());
            environment.update(&[0]);
            environment.update(value.as_encoded_bytes());
            environment.update(&[0]);
        }
    }
    if let Some(path) = &dll {
        ensure!(file_hash(path)? == validator_hash, "validator changed during measurement");
    }
    let facts = &mut meta.facts;
    macro_rules! record {($($name:literal => $value:expr),*$(,)?)=>{$(facts.insert($name.into(),($value).to_string());)*}}
    record!(
        "profile"=>profile,"vendor"=>vendor,"device"=>device,"wine"=>wine,
        "amd"=>emit::host_is_amd(),"nvidia"=>emit::host_nvidia(),"rdna2"=>emit::host_is_rdna2(),"rx9000"=>emit::host_rx_9000(),
        "max_wave"=>emit::host_max_wave(),"wave32"=>emit::host_uses_wave32(),"heap"=>emit::view_heap_limit(),"title"=>emit::view_title_limit(),
        "float"=>emit::host_float_bits(),"passes"=>emit::shader_opt(),"kills"=>emit::kills_go_on_key().unwrap_or_default(),
        "coherent"=>emit::coherent_views_enabled(),"bvh"=>emit::bvh_fences_enabled(),"first_lane"=>emit::heap_first_lane_enabled(),
        "classifier"=>emit::classifier_uint(),"no_live"=>emit::no_live_quads(),"promote"=>emit::promote_bindings_enabled(),
        "root_guard"=>emit::root_budget_guard(),"loop_limit"=>emit::loop_limit(),"loop_report"=>emit::loop_report(),
        "environment"=>environment.finalize().to_hex(),"toolchain"=>include_str!("../../../../rust-toolchain.toml").replace("\r\n","\n"),
        "diagnostics"=>cfg!(feature="diagnostics"),"debug"=>cfg!(debug_assertions),"host"=>true,
        "validator"=>validator_hash,
        "files"=>files,"occurrences"=>occurrences,"duplicates"=>occurrences-counts.len() as u64,"programs"=>counts.len(),
        "errors"=>rows.iter().filter(|r|r.status!=Status::Ok).count(),"skips"=>0,
        "fallbacks"=>rows.iter().filter(|r|r.live_fallback).count(),"corpus"=>corpus.finalize().to_hex(),
    );
    let settings = emit::effective_settings();
    meta.details.insert("plain_ints".into(), settings.plain_ints.to_string());
    meta.details.insert("sources".into(), emit::key::SOURCES_DIGEST.into());
    meta.details
        .insert("settings_hash".into(), emit::key::hex(&emit::settings_hash(&settings)));
    meta.details.insert("policy".into(), format!("{:?}", settings.facts));
    meta.details.insert("jobs".into(), jobs.to_string());
    meta.details
        .insert("binary".into(), file_hash(&std::env::current_exe()?)?);
    meta.details
        .insert("validator_path".into(), dll.unwrap_or_default().display().to_string());
    meta.details.insert(
        "kills_elsewhere".into(),
        emit::kills_go_on_elsewhere().unwrap_or_default(),
    );
    Ok(Inventory { rows, meta })
}

pub(crate) fn run(paths: Vec<PathBuf>, out: &Path, profile: &str, validate: bool, jobs: Option<usize>) -> Result<()> {
    let jobs = jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, usize::from));
    ensure!(jobs > 0, "jobs must be positive");
    let paths = crate::default_paths(paths)?;
    publish(profile)?;
    let inventory = collect(&paths, validate, jobs)?;
    inventory.write(out)?;
    ensure!(
        !inventory.rows.iter().any(|r| r.validation == Validation::Fail),
        "DXIL validation failed"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixel_has_four_forms() {
        assert_eq!(
            Form::for_stage(Some(HwStage::Ps)),
            [Form::Base, Form::Quad, Form::BaseLean, Form::QuadLean]
        );
    }
    #[test]
    fn nonpixel_has_two_forms() {
        for stage in [HwStage::Vs, HwStage::Cs, HwStage::Ms] {
            assert_eq!(Form::for_stage(Some(stage)), [Form::Base, Form::BaseLean])
        }
    }
    #[test]
    fn replacement_failure_cannot_be_hidden() {
        let mut details = BTreeMap::new();
        let rows = observe(b"invalid", [1; 32], &mut None, &mut details);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status, Status::NotDxbc);
        assert!(rows[0].body.is_none() && rows[0].abi.is_none() && rows[0].dxil.is_none());
        assert_eq!(details.len(), 1);
    }
    #[test]
    fn validator_mutation_cannot_change_digests() {
        let shader = emit::host::stub_ps();
        let hash = larp_gpu::shader_cache::body_digest(&shader);
        let original = shader.dxil.clone();
        validate_copy(&shader.dxil, |bytes| {
            bytes.fill(0);
            Ok(())
        })
        .unwrap();
        assert_eq!(original, shader.dxil);
        assert_eq!(hash, larp_gpu::shader_cache::body_digest(&shader));
    }
    #[test]
    fn distinct_containers_with_identical_code_survive() {
        let a=emit::key::unhex::<172>("445842430000000000000000000000000000000001000000ac00000001000000240000004458494c800000000000000000000000000000000000000000000000000000005844415401000000240000000d0000003000000050000000584243480300000038000000000000001401000000000000789c730b0ef66564646060616400033608c5f07edfda7ba460a83638c0259e016340ed6341925340574c2300b21a863141e37e00d8763027").unwrap();
        let mut b = a;
        b[4] = 1;
        assert_ne!(blake3::hash(&a), blake3::hash(&b));
        assert_eq!(emit::translate(&a).unwrap().dxil, emit::translate(&b).unwrap().dxil);
        assert_eq!(sources(&[a, b].concat()).len(), 2);
    }
    #[test]
    fn invalid_arguments_precede_publication() {
        assert!(run(vec![], Path::new("unused"), "amd", false, Some(0)).is_err());
        assert!(publish("unknown").is_err());
        assert!(FIXTURE.get().is_none());
    }
}
