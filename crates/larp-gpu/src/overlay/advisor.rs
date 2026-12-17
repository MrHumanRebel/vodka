//! The performance advisor: what limits the frame rate now (the `Limiter:`
//! row of the performance panel, F9, and of the settings menu, F10), and
//! alerts in the middle of the top of the picture for problems the player
//! can fix: the card's memory full, the PC's memory (RAM and pagefile) or
//! the shared GPU memory nearly gone, and a large pipeline backlog in the
//! world.
//!
//! Adapted conceptually from TrustNo1/Darner at revision `04007a3`,
//! `crates/darner-gpu/src/overlay/display.rs` (GPL-3.0-or-later): naming
//! the frame's limiter from the GPU's busy share, the frame cap and memory
//! pressure, with the setting that helps. Rewritten for VODKA's overlay
//! and figures; this file is distributed under GPL-3.0-or-later like the
//! rest of VODKA.
//!
//! Cost: a present adds one relaxed counter ([`frame`], by
//! `super::perf::frame`). A worker thread, started from the frame line's
//! once-a-second call (`super::perf::second`), samples every [`TICK`]
//! while frames are presented: the system's memory figures and the
//! layer's own atomics, never on the recording threads. Healthy with
//! `perf_alerts = auto` (the default) nothing is shown, so the present
//! still reads one flag. An alert shows only after its problem lasted
//! [`SUSTAIN`] ([`SHADERS_SUSTAIN`] for pending pipelines) and clears
//! after [`RECOVER`] without it, so a single slow sample never pops
//! anything up. While it clears it keeps saying what raised it. After
//! clearing, only that kind of alert waits out [`COOLDOWN`] before it
//! can start building up again. The limiter remains live.
//!
//! Full memory and a pipeline backlog count as problems only when they hurt: a
//! card nearly full or a few pipelines queued while the frames keep to
//! the cap (or to [`UNCAPPED_IMPAIRED`] without one) raise nothing, and
//! the limiter stays `FPS cap`. Only the card past its budget (Windows
//! moving the rest into shared GPU memory), the layer's streaming
//! pressure past its target, low RAM and pagefile, or a flood of
//! pipelines are problems whatever the frame rate. Ordinary CPU-bound,
//! GPU-bound or capped frames never raise an alert.
//!
//! [`DISMISS_KEY`] (`larp_hle`'s gameinput) dismisses the alerts for the
//! rest of the session, or with `perf_alerts = always` hides and shows the
//! top bar ([`hotkey`]).

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{Band, Panel, Row, Span, Tone};
use crate::console::Console;

/// The key that dismisses an alert, as its text says. F8 is taken by the
/// vehicle auto-center cycle (`larp_hle` mnk) and, in diagnostics builds,
/// by the pass recorder; F5, F6, F7, F9 and F10 are VODKA's too.
pub const DISMISS_KEY: &str = "F11";

/// How often the worker samples and decides.
pub const TICK: Duration = Duration::from_millis(500);
/// A memory problem lasts this long before its alert shows.
pub const SUSTAIN: Duration = Duration::from_secs(5);
/// A large pipeline backlog lasts this long before its alert shows.
pub const SHADERS_SUSTAIN: Duration = Duration::from_secs(3);
/// An alert clears after its problem is gone this long.
pub const RECOVER: Duration = Duration::from_secs(3);
/// Time after recovery before the same problem can start sustaining again.
pub const COOLDOWN: Duration = Duration::from_secs(180);

/// Streaming pressure (`crate::cardmem::pressure_level`) from which the
/// card's memory is full: past the layer's target, distant textures thinned.
const VRAM_FULL_LEVEL: u32 = 2;
/// The card's memory in use, as a share of its DXGI budget, that is nearly
/// full: a problem while the frame rate suffers ([`impaired`]).
const VRAM_NEAR_SHARE: f64 = 0.98;
/// With streaming pressure already rising, warn sooner if frames suffer.
const VRAM_PRESSURE_SHARE: f64 = 0.95;
/// RAM and pagefile left (commit headroom) under which memory is low.
const LOW_COMMIT: u64 = 2 << 30;
/// The shared GPU memory in use, as a share of its budget, that is full.
const SHARED_FULL_SHARE: f64 = 0.90;
/// Pipelines queued that are the limiter while the frame rate suffers.
const SOME_COMPILE: u64 = 4;
/// Pipelines queued that are the limiter, and an alert's problem while the
/// frame rate suffers.
const HEAVY_COMPILE: u64 = 10;
/// Pipelines queued that are an alert's problem whatever the frame rate.
const FLOOD_COMPILE: u64 = 20;
/// The GPU's busy share (percent) from which it is the limit.
const GPU_BOUND_BUSY: f32 = 85.0;
/// The share of the frame cap at which the cap is the limit.
const CAP_SHARE: f32 = 0.95;
/// The share of the frame cap under which capped frames suffer.
const CAP_IMPAIRED: f32 = 0.90;
/// Frames a second under which frames without a cap suffer.
pub const UNCAPPED_IMPAIRED: f32 = 45.0;
/// The highest cap F10's `Frame-rate cap` offers (`larp_game` settings'
/// `frame_rate` choices): at it, raising the cap is no advice.
pub const HIGHEST_CAP: u32 = 60;

/// Columns of the alert banner and of the `always` limiter bar.
pub(super) const ALERT_COLUMNS: u16 = 84;
/// Where the summary starts in the bar, after `Limiter:`.
const BAR_VALUE_AT: u16 = 9;
/// The longest summary ([`Diagnosis::summary`]), figures up to 9999 GB:
/// what the settings menu's row holds after its `Limiter:` label.
pub const SUMMARY_MOST: usize = 66;
const BAR_COLUMNS: u16 = BAR_VALUE_AT + SUMMARY_MOST as u16;

/// `perf_alerts`: when the advisor shows anything outside F9 and F10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Alerts for fixable problems only, after they last (the default).
    Auto = 0,
    /// The limiter bar at all times, alerts in its place when they hold.
    Always = 1,
    /// Nothing outside F9 and F10.
    Off = 2,
}

impl Mode {
    /// The mode for the `perf_alerts` setting's value (`larp_game`
    /// settings: `off` 0, `auto` 1, `always` 2; `None` its default).
    pub fn from_setting(value: Option<f64>) -> Mode {
        match value {
            Some(0.0) => Mode::Off,
            Some(2.0) => Mode::Always,
            _ => Mode::Auto,
        }
    }

    fn from_u8(v: u8) -> Mode {
        match v {
            1 => Mode::Always,
            2 => Mode::Off,
            _ => Mode::Auto,
        }
    }
}

static MODE: AtomicU8 = AtomicU8::new(Mode::Auto as u8);

/// Sets `perf_alerts`; it takes effect at the worker's next sample.
pub fn set_mode(mode: Mode) {
    MODE.store(mode as u8, Ordering::Relaxed);
}

/// `perf_alerts` as it stands.
pub fn mode() -> Mode {
    Mode::from_u8(MODE.load(Ordering::Relaxed))
}

/// The title's frame cap in frames a second; 0 none known.
static FRAME_CAP: AtomicU32 = AtomicU32::new(0);

/// The frame cap the title runs at (`frame_rate`, the layer's or the
/// title's own); `None` or 0 for none.
pub fn note_frame_cap(fps: Option<u32>) {
    FRAME_CAP.store(fps.unwrap_or(0), Ordering::Relaxed);
}

/// The title's frames that reached the host's present.
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// One of the title's frames reached the host's present.
#[inline]
pub(crate) fn frame() {
    FRAMES.fetch_add(1, Ordering::Relaxed);
}

/// A memory segment group's use and DXGI budget, bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub used: u64,
    pub budget: u64,
}

impl Usage {
    fn share_at_least(self, share: f64) -> bool {
        self.used as f64 >= self.budget as f64 * share
    }
}

/// What one sample saw.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AdvisorSample {
    /// The title's frames a second since the last sample.
    pub fps: Option<f32>,
    /// The GPU's busy share of the last second, percent.
    pub gpu_busy: Option<f32>,
    /// The card's own memory; `None` when DXGI did not say (or said no
    /// budget).
    pub vram: Option<Usage>,
    /// The PC's memory shared with the card; `None` likewise.
    pub shared: Option<Usage>,
    /// `crate::cardmem::pressure_level`.
    pub pressure_level: u32,
    /// What the system could still commit (RAM + pagefile), bytes.
    pub commit_left: Option<u64>,
    /// Pipelines being made and queued.
    pub compiling: u64,
    /// The startup hold is on (its own progress bar shows).
    pub startup: bool,
    /// The frame cap, frames a second.
    pub cap: Option<u32>,
    pub neural_rendering: bool,
    pub ray_reconstruction: bool,
    pub frame_generation: bool,
}

/// Whether the frame rate suffers: under 90% of the cap, or without one
/// under [`UNCAPPED_IMPAIRED`]. Not known is not.
fn impaired(s: &AdvisorSample) -> bool {
    let Some(fps) = s.fps else {
        return false;
    };
    match s.cap {
        Some(cap) => fps < cap as f32 * CAP_IMPAIRED,
        None => fps < UNCAPPED_IMPAIRED,
    }
}

/// The card's memory full whatever the frame rate: the layer's streaming
/// past its target, or the card past its budget, which Windows makes up
/// for by moving the rest into shared GPU memory.
fn vram_spills(s: &AdvisorSample) -> bool {
    s.pressure_level >= VRAM_FULL_LEVEL || s.vram.is_some_and(|v| v.used > v.budget)
}

fn vram_full(s: &AdvisorSample) -> bool {
    vram_spills(s)
        || (impaired(s)
            && s.vram.is_some_and(|v| {
                v.share_at_least(VRAM_NEAR_SHARE)
                    || (s.pressure_level >= 1 && v.share_at_least(VRAM_PRESSURE_SHARE))
            }))
}

fn low_commit(s: &AdvisorSample) -> Option<u64> {
    s.commit_left.filter(|&left| left < LOW_COMMIT)
}

fn shared_full(s: &AdvisorSample) -> Option<Usage> {
    s.shared.filter(|u| u.share_at_least(SHARED_FULL_SHARE))
}

/// Pipelines enough to be the limiter.
fn compiling(s: &AdvisorSample) -> bool {
    s.compiling >= HEAVY_COMPILE || (s.compiling >= SOME_COMPILE && impaired(s))
}

/// What the GPU-bound fix names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuFix {
    /// Neural Rendering is on: it costs most.
    NeuralRendering,
    /// Frame generation is off: it multiplies what is shown.
    FrameGeneration,
    /// Both as they are: a lighter render.
    Resolution,
}

/// Which settings can free VRAM in the current configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VramFix {
    NeuralRendering,
    RayReconstruction,
    TextureDetail,
}

fn vram_fix(s: &AdvisorSample) -> VramFix {
    if s.neural_rendering {
        VramFix::NeuralRendering
    } else if s.ray_reconstruction {
        VramFix::RayReconstruction
    } else {
        VramFix::TextureDetail
    }
}

/// What limits the frame rate now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Diagnosis {
    /// No GPU figures yet.
    Measuring,
    /// `usage`: `None` when DXGI did not say (streaming pressure did).
    VramFull { usage: Option<Usage>, fix: VramFix },
    /// `left`: commit headroom, or with `shared` the shared GPU memory left.
    LowMemory { left: u64, shared: bool },
    CompilingShaders { left: u64 },
    FrameCap { cap: u32 },
    GpuBound { busy: f32, fix: GpuFix },
    CpuBound { busy: f32, frame_generation: bool },
}

/// Classifies `s`: the card's memory, then the PC's, then pending pipelines,
/// the frame cap, and last which of the GPU and the CPU the frames wait on.
pub fn diagnose(s: &AdvisorSample) -> Diagnosis {
    if vram_full(s) {
        return Diagnosis::VramFull { usage: s.vram, fix: vram_fix(s) };
    }
    if let Some(left) = low_commit(s) {
        return Diagnosis::LowMemory { left, shared: false };
    }
    if let Some(u) = shared_full(s) {
        return Diagnosis::LowMemory { left: u.budget.saturating_sub(u.used), shared: true };
    }
    if compiling(s) {
        return Diagnosis::CompilingShaders { left: s.compiling };
    }
    if let (Some(cap), Some(fps)) = (s.cap.filter(|&c| c > 0), s.fps)
        && fps >= cap as f32 * CAP_SHARE
    {
        return Diagnosis::FrameCap { cap };
    }
    let Some(busy) = s.gpu_busy.filter(|b| b.is_finite()) else {
        return Diagnosis::Measuring;
    };
    if busy >= GPU_BOUND_BUSY {
        let fix = if s.neural_rendering {
            GpuFix::NeuralRendering
        } else if !s.frame_generation {
            GpuFix::FrameGeneration
        } else {
            GpuFix::Resolution
        };
        Diagnosis::GpuBound { busy, fix }
    } else {
        Diagnosis::CpuBound { busy, frame_generation: s.frame_generation }
    }
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1u32 << 30)
}

fn architecture(adapter: &str) -> &'static str {
    let lower = adapter.trim_end_matches('\0').to_ascii_lowercase();
    // Workstation model numbers overlap multiple GeForce generations.
    if lower.contains("rtx") {
        for word in lower.split_ascii_whitespace() {
            match word {
                "blackwell" => return "blackwell",
                "ada" => return "ada",
                "quadro" => return "turing",
                _ => {}
            }
        }
    }
    if let Some((_, suffix)) = lower.split_once("rx") {
        let model = suffix.trim_start().as_bytes();
        if model.iter().take_while(|b| b.is_ascii_digit()).count() == 4 {
            return match model[0] {
                b'6' => "rdna2",
                b'7' => "rdna3",
                b'9' => "rdna4",
                _ => "unknown",
            };
        }
    }
    let name = lower.replace(' ', "");
    for (model, arch) in [
        ("titanrtx", "turing"),
        ("rtxa", "ampere"),
        ("rtx2050", "ampere"),
        ("rtx20", "turing"),
        ("gtx16", "turing"),
        ("rtx30", "ampere"),
        ("rtx40", "ada"),
        ("rtx50", "blackwell"),
        ("intel(r)arc", "arc"),
        ("intelarc", "arc"),
    ] {
        if name.contains(model) {
            return arch;
        }
    }
    "unknown"
}

/// Approximate working set for log triage only. The alert itself still
/// depends on sustained, measured pressure.
#[derive(Default)]
struct Config {
    console: Console,
    output: (u32, u32),
    rr: bool,
    neural: bool,
    fg: u32,
    warp: bool,
    preset: Option<String>,
}

impl Config {
    fn current() -> Option<Self> {
        let output = crate::dlss::output_size()?;
        let preset = crate::dlss::active_preset();
        Some(Self {
            console: crate::console::current(),
            output,
            // Switching to SR would be a change only if RR last succeeded.
            rr: preset.is_some() && crate::rr::ready() && crate::rr::switching(false),
            neural: crate::dlss::nr::epoch() != 0,
            fg: crate::xefg::status().map_or_else(|| crate::dlssfg::generated_each() + 1, |(_, each)| each),
            warp: crate::framewarp::active(),
            preset,
        })
    }

    fn estimate_gb(&self) -> f64 {
        // RTX 3070 anchors in hundredths of a GiB. The 6.80 Series X
        // measurement already includes the 1.10 cost of 4K output.
        let base = match self.console {
            Console::SeriesS => 540,
            Console::SeriesX => 570,
        };
        let pixels = u64::from(self.output.0) * u64::from(self.output.1);
        let resolution = if pixels >= 3840 * 2160 { 110 } else if pixels >= 2560 * 1440 { 50 } else { 0 };
        let fg = match self.fg {
            0 | 1 => 0,
            2 => 45,
            3 => 60,
            _ => 75,
        };
        let extras = 90 * i32::from(self.rr) + 80 * i32::from(self.neural) + 25 * i32::from(self.warp);
        f64::from(base + resolution + fg + extras) / 100.0
    }

    fn fit(&self, budget: u64, arch: &str) -> &'static str {
        // DXGI already discounts physical VRAM. Allow another 0.55 GiB
        // for streaming peaks, matching the launcher's headroom threshold.
        let budget_gb = gb(budget);
        let est_gb = self.estimate_gb();
        if est_gb >= budget_gb {
            "over"
        } else if est_gb >= (budget_gb - 0.55).max(0.0) || self.heavy_preset(arch) {
            "tight"
        } else {
            "fits"
        }
    }

    fn heavy_preset(&self, arch: &str) -> bool {
        !self.rr && matches!(arch, "turing" | "ampere") && matches!(self.preset.as_deref(), Some("M" | "L"))
    }

    fn log(&self, budget: u64, arch: &str) {
        let console = if self.console == Console::SeriesX { "series_x" } else { "series_s" };
        let (w, h) = self.output;
        let mut features = vec![console.to_owned(), format!("{w}x{h}")];
        if self.rr {
            features.push("ray_reconstruction".into());
        }
        if self.neural {
            features.push("neural_rendering".into());
        }
        if self.fg > 1 {
            features.push(format!("frame_generation={}x", self.fg));
        }
        if self.warp {
            features.push("frame_warp".into());
        }
        if let Some(preset) = &self.preset {
            features.push(format!("dlss_preset={preset}"));
        }
        if self.heavy_preset(arch) {
            features.push("heavy_compute".into());
        }
        tracing::info!(
            config_fit = %self.fit(budget, arch), est_gb = format_args!("{:.2}", self.estimate_gb()),
            budget_gb = format_args!("{:.2}", gb(budget)), %arch,
            features = format_args!("[{}]", features.join(",")), "performance advisor: configuration estimate"
        );
    }
}

fn current_fit() -> Option<(Config, u64, &'static str)> {
    let config = Config::current()?;
    let budget = crate::cardmem::fresh_figures()?.budget;
    if budget == 0 {
        return None;
    }
    let arch = crate::host::host()
        .and_then(|h| h.nr_adapter())
        .map_or("unknown", |desc| architecture(&String::from_utf16_lossy(&desc.Description)));
    Some((config, budget, arch))
}

// Let frame generation, neural rendering and the in-world budget settle.
fn ready_to_stamp(world: Option<Duration>) -> bool {
    world.is_some_and(|elapsed| elapsed >= Duration::from_secs(5))
}

impl Diagnosis {
    /// The `Limiter:` row's text, at most [`SUMMARY_MOST`] characters.
    pub fn summary(&self) -> String {
        match *self {
            Diagnosis::Measuring => "measuring...".into(),
            Diagnosis::VramFull { usage, fix } => {
                let fix = match fix {
                    VramFix::NeuralRendering => "turn off NR or Texture detail",
                    VramFix::RayReconstruction => "lower Texture detail or RR",
                    VramFix::TextureDetail => "lower Texture detail or DLSS",
                };
                match usage {
                    Some(u) => format!("VRAM FULL ({:.1}/{:.1} GB) - {fix}", gb(u.used), gb(u.budget)),
                    None => format!("VRAM FULL - {fix}"),
                }
            }
            Diagnosis::LowMemory { left, shared: false } => {
                format!("LOW MEMORY ({:.1} GB left) - close background apps", gb(left))
            }
            Diagnosis::LowMemory { left, shared: true } => {
                format!("LOW MEMORY ({:.1} GB shared GPU left) - close background apps", gb(left))
            }
            Diagnosis::CompilingShaders { left } => format!("Preparing pipelines ({left} left)"),
            Diagnosis::FrameCap { cap } if cap >= HIGHEST_CAP => {
                format!("Capped at {cap} FPS (F10 -> Frame-rate cap)")
            }
            Diagnosis::FrameCap { cap } => format!("FPS cap ({cap} FPS) - raise cap in F10"),
            Diagnosis::GpuBound { busy, fix } => {
                let fix = match fix {
                    GpuFix::NeuralRendering => "turn off Neural Rendering or lower DLSS mode",
                    GpuFix::FrameGeneration => "enable Frame Gen or lower DLSS mode",
                    GpuFix::Resolution => "lower DLSS mode or resolution",
                };
                format!("GPU ({busy:.0}% busy) - {fix}")
            }
            Diagnosis::CpuBound { busy, frame_generation } => {
                let fix = if frame_generation {
                    "close background apps (graphics won't help)"
                } else {
                    "enable Frame Gen (lower graphics won't help)"
                };
                format!("CPU (GPU {busy:.0}% busy) - {fix}")
            }
        }
    }

    /// The figure for the performance panel's `limiter` row, at most 21
    /// characters.
    pub fn short(&self) -> String {
        match *self {
            Diagnosis::Measuring => "-".into(),
            Diagnosis::VramFull { usage: Some(u), .. } => format!("VRAM {:.1}/{:.1} GB", gb(u.used), gb(u.budget)),
            Diagnosis::VramFull { usage: None, .. } => "VRAM full".into(),
            Diagnosis::LowMemory { left, shared: false } => format!("RAM {:.1} GB left", gb(left)),
            Diagnosis::LowMemory { left, shared: true } => format!("shared {:.1} GB left", gb(left)),
            Diagnosis::CompilingShaders { left } if left > 999_999 => "999k+ pipelines left".into(),
            Diagnosis::CompilingShaders { left } => format!("{left} pipelines left"),
            Diagnosis::FrameCap { cap } => format!("FPS cap {cap}"),
            Diagnosis::GpuBound { busy, .. } => format!("GPU {busy:.0}% busy"),
            Diagnosis::CpuBound { busy, .. } => format!("CPU (GPU {busy:.0}%)"),
        }
    }

    /// What helps, for the performance panel, at most 30 characters.
    pub fn tip(&self) -> Option<&'static str> {
        Some(match *self {
            Diagnosis::Measuring => return None,
            Diagnosis::VramFull { fix, .. } => match fix {
                VramFix::NeuralRendering => "off NR or lower Texture detail",
                VramFix::RayReconstruction => "lower Texture detail or off RR",
                VramFix::TextureDetail => "lower Texture detail or DLSS",
            },
            Diagnosis::LowMemory { .. } => "close background apps",
            Diagnosis::CompilingShaders { .. } => "clears by itself",
            Diagnosis::FrameCap { cap } if cap >= HIGHEST_CAP => "no higher cap in F10",
            Diagnosis::FrameCap { .. } => "raise the cap in F10",
            Diagnosis::GpuBound { fix: GpuFix::NeuralRendering, .. } => "turn off Neural Rendering",
            Diagnosis::GpuBound { fix: GpuFix::FrameGeneration, .. } => "enable Frame Gen",
            Diagnosis::GpuBound { fix: GpuFix::Resolution, .. } => "lower DLSS or resolution",
            Diagnosis::CpuBound { frame_generation: false, .. } => "Frame Gen; graphics won't help",
            Diagnosis::CpuBound { frame_generation: true, .. } => "close background apps",
        })
    }

    /// A memory problem: the performance panel shows it even when small.
    pub fn is_memory(&self) -> bool {
        matches!(self, Diagnosis::VramFull { .. } | Diagnosis::LowMemory { .. })
    }

    /// The colour the limiter is said in.
    pub fn tone(&self) -> Tone {
        match self {
            Diagnosis::Measuring => Tone::Dim,
            Diagnosis::VramFull { .. } | Diagnosis::LowMemory { .. } => Tone::Rgb(super::danger_rgb()),
            Diagnosis::CompilingShaders { .. } => Tone::Fixed,
            Diagnosis::FrameCap { .. } | Diagnosis::GpuBound { .. } | Diagnosis::CpuBound { .. } => Tone::Value,
        }
    }
}

/// The problems an alert is raised for, highest priority first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    Vram = 0,
    Memory = 1,
    SharedMemory = 2,
    Shaders = 3,
}

const KINDS: [AlertKind; 4] = [AlertKind::Vram, AlertKind::Memory, AlertKind::SharedMemory, AlertKind::Shaders];

impl AlertKind {
    fn sustain(self) -> Duration {
        if self == AlertKind::Shaders { SHADERS_SUSTAIN } else { SUSTAIN }
    }
}

/// What raised an alert, with the figures of a sample that had it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cause {
    /// The card's memory; `usage` `None` when DXGI did not say.
    Vram { usage: Option<Usage>, fix: VramFix },
    /// RAM and pagefile: what could still be committed.
    LowCommit { left: u64 },
    /// The shared GPU memory.
    SharedFull { usage: Usage },
    /// Pipelines queued.
    Shaders { left: u64 },
}

/// Which alerts' problems `s` has, by [`AlertKind`], and their figures.
/// Pipeline preparation under the startup hold has its own progress bar.
pub fn conditions(s: &AdvisorSample) -> [Option<Cause>; KINDS.len()] {
    let vram = vram_full(s).then_some(Cause::Vram { usage: s.vram, fix: vram_fix(s) });
    // Each cause sustains and recovers independently. A single shared-memory
    // spike must not replace a recovering commit warning or inherit its timer.
    let memory = low_commit(s).map(|left| Cause::LowCommit { left });
    let shared = shared_full(s).map(|usage| Cause::SharedFull { usage });
    let heavy = s.compiling >= FLOOD_COMPILE || (s.compiling >= HEAVY_COMPILE && impaired(s));
    let shaders = (!s.startup && heavy).then_some(Cause::Shaders { left: s.compiling });
    [vram, memory, shared, shaders]
}

/// One alert's problem over time.
#[derive(Debug, Clone, Copy)]
struct Track {
    /// Since when the problem is there, and since when it is gone.
    on_since: Option<Instant>,
    off_since: Option<Instant>,
    cooled_until: Option<Instant>,
    active: bool,
    /// The last sample's cause that had the problem: what the alert says
    /// until it clears, also while it recovers.
    cause: Option<Cause>,
}

impl Track {
    const NEW: Track = Track { on_since: None, off_since: None, cooled_until: None, active: false, cause: None };

    fn step(&mut self, now: Instant, cause: Option<Cause>, sustain: Duration) {
        if self.cooled_until.is_some_and(|until| now < until) {
            return;
        }
        self.cooled_until = None;
        if let Some(cause) = cause {
            // Streaming pressure can persist through a failed DXGI query.
            // Keep the last measured figures but use the current settings.
            self.cause = Some(match (self.cause, cause) {
                (Some(Cause::Vram { usage: Some(u), .. }), Cause::Vram { usage: None, fix }) => {
                    Cause::Vram { usage: Some(u), fix }
                }
                _ => cause,
            });
            self.off_since = None;
            let since = *self.on_since.get_or_insert(now);
            if !self.active && now.duration_since(since) >= sustain {
                self.active = true;
            }
        } else {
            self.on_since = None;
            if self.active {
                let since = *self.off_since.get_or_insert(now);
                if now.duration_since(since) >= RECOVER {
                    self.active = false;
                    self.off_since = None;
                    self.cooled_until = Some(now + COOLDOWN);
                }
            }
            if !self.active {
                self.cause = None;
            }
        }
    }
}

/// The alerts' state: hysteresis per problem, and the player's choices.
#[derive(Debug)]
pub struct Alerts {
    tracks: [Track; KINDS.len()],
    /// Dismissed with [`DISMISS_KEY`] for this session (`auto`).
    dismissed: bool,
    /// The bar hidden with [`DISMISS_KEY`] (`always`).
    bar_hidden: bool,
    /// The alert shown after the last step.
    shown: Option<AlertKind>,
}

impl Default for Alerts {
    fn default() -> Self {
        Self::new()
    }
}

impl Alerts {
    pub const fn new() -> Alerts {
        Alerts { tracks: [Track::NEW; KINDS.len()], dismissed: false, bar_hidden: false, shown: None }
    }

    fn step_sample(&mut self, now: Instant, sample: &AdvisorSample, mode: Mode) {
        self.step(now, conditions(sample), mode);
        // Turning off a feature may itself relieve pressure. While the
        // warning recovers, keep its figures but drop advice to turn it off.
        let vram = &mut self.tracks[AlertKind::Vram as usize];
        if vram.off_since.is_some() && let Some(Cause::Vram { fix, .. }) = &mut vram.cause {
            *fix = vram_fix(sample);
        }
    }

    /// Steps by one sample's [`conditions`] at `now`; the alert to show.
    pub fn step(&mut self, now: Instant, on: [Option<Cause>; KINDS.len()], mode: Mode) -> Option<AlertKind> {
        for (track, (kind, cause)) in self.tracks.iter_mut().zip(KINDS.into_iter().zip(on)) {
            track.step(now, cause, kind.sustain());
        }
        self.shown = match mode {
            Mode::Off => None,
            Mode::Auto if self.dismissed => None,
            Mode::Always if self.bar_hidden => None,
            Mode::Auto | Mode::Always => KINDS.into_iter().zip(self.tracks).find(|(_, t)| t.active).map(|(k, _)| k),
        };
        self.shown
    }

    /// No frames were presented: a problem not shown yet starts lasting
    /// again from the next sample, so a pause never counts towards it.
    pub fn pause(&mut self) {
        for track in &mut self.tracks {
            if !track.active {
                track.on_since = None;
                track.off_since = None;
                track.cause = None;
            }
        }
    }

    /// [`DISMISS_KEY`] was pressed: an alert shown is dismissed for the
    /// session (`auto`), the bar is hidden or shown again (`always`).
    /// Whether the press did anything (else the title keeps the key).
    pub fn hotkey(&mut self, mode: Mode) -> bool {
        match mode {
            Mode::Always => {
                self.bar_hidden = !self.bar_hidden;
                if self.bar_hidden {
                    self.shown = None;
                }
                true
            }
            Mode::Auto if self.shown.is_some() => {
                self.dismissed = true;
                self.shown = None;
                true
            }
            Mode::Auto | Mode::Off => false,
        }
    }

    /// The banner for the top of the picture: the alert shown, with what
    /// raised it, else the limiter bar with `always`, else none.
    pub fn banner(&self, mode: Mode, diagnosis: &Diagnosis) -> Option<Panel> {
        match (self.shown, mode) {
            (Some(kind), _) => self.tracks[kind as usize].cause.map(alert_panel),
            (None, Mode::Always) if !self.bar_hidden => Some(bar_panel(diagnosis)),
            _ => None,
        }
    }
}

/// The three lines of an alert: what is wrong, what helps, how to hide it.
pub fn alert_lines(cause: Cause) -> [String; 3] {
    const VRAM_EFFECT: &str = "FPS drops, stutters & slow/blurry textures";
    const MEMORY_EFFECT: &str = "risk of heavy stutters or crash";
    const MEMORY_FIX: &str = "Fix: Close browser/background apps, or free disk space for Windows pagefile";
    let (what, fix) = match cause {
        Cause::Vram { usage, fix } => (
            match usage {
                Some(u) => format!("VRAM NEARLY FULL ({:.1} / {:.1} GB) - {VRAM_EFFECT}", gb(u.used), gb(u.budget)),
                None => format!("VRAM NEARLY FULL - {VRAM_EFFECT}"),
            },
            match fix {
                VramFix::NeuralRendering => {
                    "Fix: Press F10 -> turn off Neural Rendering, lower Texture detail, or lower DLSS"
                }
                VramFix::RayReconstruction => {
                    "Fix: Press F10 -> lower Texture detail, turn off Ray Reconstruction, or DLSS"
                }
                VramFix::TextureDetail => {
                    "Fix: Press F10 -> lower Texture detail, lower DLSS mode, or lower resolution"
                }
            },
        ),
        Cause::LowCommit { left } => {
            (format!("LOW MEMORY ({:.1} GB RAM + pagefile left) - {MEMORY_EFFECT}", gb(left)), MEMORY_FIX)
        }
        Cause::SharedFull { usage } => (
            format!(
                "GPU SHARED MEMORY NEARLY FULL ({:.1} / {:.1} GB) - {MEMORY_EFFECT}",
                gb(usage.used),
                gb(usage.budget)
            ),
            MEMORY_FIX,
        ),
        Cause::Shaders { left } => (
            format!("PREPARING PIPELINES ({left} left) - brief stutters or pop-in possible"),
            "Tip: The queue clears automatically. Shader Preparation may help on the next run.",
        ),
    };
    [what, fix.to_owned(), format!("{DISMISS_KEY} to dismiss  |  F10 -> HDR & FX -> Perf Alerts to disable")]
}

/// The alert's panel, for the overlay's top ([`super::show_alert`]).
pub(super) fn alert_panel(cause: Cause) -> Panel {
    let first = match cause {
        Cause::Vram { .. } | Cause::LowCommit { .. } | Cause::SharedFull { .. } => Tone::Rgb(super::danger_rgb()),
        Cause::Shaders { .. } => Tone::Rgb(super::warn_rgb()),
    };
    let tones = [first, Tone::Rgb(super::ok_rgb()), Tone::Dim];
    let rows = alert_lines(cause)
        .into_iter()
        .zip(tones)
        .map(|(text, tone)| Row { band: Band::Plain, spans: vec![Span { column: 0, text, tone }] })
        .collect();
    Panel { columns: ALERT_COLUMNS, rows }
}

fn bar_panel(diagnosis: &Diagnosis) -> Panel {
    let spans = vec![
        Span { column: 0, text: "Limiter:".into(), tone: Tone::Dim },
        Span { column: BAR_VALUE_AT, text: diagnosis.summary(), tone: diagnosis.tone() },
    ];
    Panel { columns: BAR_COLUMNS, rows: vec![Row { band: Band::Plain, spans }] }
}

/// The latest diagnosis, and a number that changes with its summary.
static LATEST: Mutex<Option<Diagnosis>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn publish(diagnosis: Option<Diagnosis>) {
    let mut latest = LATEST.lock().unwrap_or_else(|e| e.into_inner());
    if latest.map(|d| d.summary()) != diagnosis.map(|d| d.summary()) {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    *latest = diagnosis;
}

/// The latest diagnosis; `None` before the first sample or while nothing
/// watches (`perf_alerts = off` with F9 and F10 closed).
pub fn latest() -> Option<Diagnosis> {
    *LATEST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Changes whenever [`latest`]'s summary does: the settings menu draws
/// itself again when it moved.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The settings menu's `Limiter:` row: its text and colour.
pub fn limiter() -> (String, Tone) {
    latest().map_or_else(|| ("measuring...".into(), Tone::Dim), |d| (d.summary(), d.tone()))
}

/// What the alerts' state says for the settings menu; empty with nothing
/// to say.
pub fn status() -> String {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match mode() {
        Mode::Auto if state.alerts.dismissed => format!("Alerts dismissed with {DISMISS_KEY} for this session."),
        Mode::Always if state.alerts.bar_hidden => format!("Limiter bar hidden with {DISMISS_KEY}; press it again to show."),
        _ => String::new(),
    }
}

/// The worker's state, shared with [`hotkey`].
struct Shared {
    alerts: Alerts,
    /// The banner given to the overlay last.
    drawn: Option<Panel>,
}

static STATE: Mutex<Shared> = Mutex::new(Shared { alerts: Alerts::new(), drawn: None });

/// [`DISMISS_KEY`] was pressed (`larp_hle`'s gameinput). Whether it did
/// anything; if not the title keeps the key.
pub fn hotkey() -> bool {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let mode = mode();
    if !state.alerts.hotkey(mode) {
        return false;
    }
    tracing::info!(?mode, "performance advisor: {DISMISS_KEY} pressed, banner hidden or shown");
    if state.alerts.shown.is_none() && state.drawn.take().is_some() {
        super::hide_alert();
    }
    true
}

/// Clear session state between tests without changing the configured mode or cap.
#[cfg(test)]
fn reset() {
    let drawn = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        state.alerts = Alerts::new();
        state.drawn.take()
    };
    if drawn.is_some() {
        super::hide_alert();
    }
    publish(None);
    FRAMES.store(0, Ordering::Relaxed);
}

/// Whether the worker runs (or is being started).
static STARTED: AtomicBool = AtomicBool::new(false);

/// Starts the worker (from the frame line's once-a-second call). A thread
/// that could not be made is tried again at the next call.
pub(crate) fn start() {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Err(error) = std::thread::Builder::new().name("larp-perf-advisor".into()).spawn(run) {
        STARTED.store(false, Ordering::Release);
        if !WARNED.swap(true, Ordering::Relaxed) {
            tracing::warn!(%error, "performance advisor: no thread yet, no alerts or limiter; trying again");
        }
    }
}

fn run() {
    let mut last = (Instant::now(), FRAMES.load(Ordering::Relaxed));
    let stamped = std::sync::OnceLock::new();
    loop {
        std::thread::sleep(TICK);
        let now = Instant::now();
        let frames = FRAMES.load(Ordering::Relaxed);
        let presented = frames.saturating_sub(last.1);
        let seconds = now.duration_since(last.0).as_secs_f32();
        last = (now, frames);
        let result = std::panic::catch_unwind(|| {
            if presented == 0 {
                // Nothing presented: nothing to draw on, nothing queried.
                STATE.lock().unwrap_or_else(|e| e.into_inner()).alerts.pause();
            } else {
                if stamped.get().is_none()
                    && !crate::pipeline::startup_active()
                    && ready_to_stamp(crate::world_drawn_for())
                    && let Some((config, budget, arch)) = current_fit()
                {
                    stamped.get_or_init(|| config.log(budget, arch));
                }
                tick(now, (seconds > 0.0).then(|| presented as f32 / seconds));
            }
        });
        if result.is_err() {
            tracing::warn!("performance advisor: a sample panicked");
        }
    }
}

fn tick(now: Instant, fps: Option<f32>) {
    let mode = mode();
    let watched = super::menu_shown() || super::perf::panel_open();
    if mode == Mode::Off && !watched {
        publish(None);
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        state.alerts.step(now, [None; KINDS.len()], mode);
        if state.drawn.take().is_some() {
            super::hide_alert();
        }
        return;
    }
    let sample = gather(fps);
    let diagnosis = diagnose(&sample);
    publish(Some(diagnosis));
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = state.alerts.shown;
    state.alerts.step_sample(now, &sample, mode);
    let banner = state.alerts.banner(mode, &diagnosis);
    if banner == state.drawn {
        return;
    }
    match &banner {
        Some(panel) => super::show_alert(panel.clone()),
        None => super::hide_alert(),
    }
    let shown = state.alerts.shown;
    state.drawn = banner;
    drop(state);
    if let Some(kind) = shown && shown != previous {
        if kind == AlertKind::Vram {
            let config_fit = current_fit().map_or("unknown", |(config, budget, arch)| config.fit(budget, arch));
            tracing::info!(?kind, %config_fit, summary = %diagnosis.summary(), "performance advisor: alert shown");
        } else {
            tracing::info!(?kind, summary = %diagnosis.summary(), "performance advisor: alert shown");
        }
    }
}

/// The figures of one sample: the system's memory queries and the layer's
/// own atomics, on the worker.
fn gather(fps: Option<f32>) -> AdvisorSample {
    let groups = crate::host::host().and_then(|h| h.video_memory_groups());
    let usage = |group: usize| {
        groups.map(|g| Usage { used: g[group][1], budget: g[group][0] }).filter(|u| u.budget > 0)
    };
    let [_, _, _, waiting] = crate::pipeline::host_counts();
    AdvisorSample {
        fps,
        gpu_busy: super::perf::gpu_busy(),
        vram: usage(0),
        shared: usage(1),
        pressure_level: crate::cardmem::pressure_level(),
        commit_left: crate::host::available_commit_headroom(),
        compiling: waiting,
        startup: crate::pipeline::startup_active(),
        cap: Some(FRAME_CAP.load(Ordering::Relaxed)).filter(|&c| c > 0),
        neural_rendering: crate::dlss::nr::asked(),
        ray_reconstruction: crate::rr::ready() && crate::rr::switching(false),
        frame_generation: crate::dlssfg::generated_each() > 0 || crate::xefg::status().is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn config_stamp_waits_for_five_seconds_of_world_rendering() {
        assert!(!ready_to_stamp(None));
        assert!(!ready_to_stamp(Some(Duration::from_millis(4999))));
        assert!(ready_to_stamp(Some(Duration::from_secs(5))));
    }

    #[test]
    fn config_fit_accounts_for_streaming_headroom_and_output() {
        let mut cfg = Config {
            console: Console::SeriesS,
            output: (1920, 1080),
            preset: Some("K".into()),
            ..Default::default()
        };
        assert_eq!(cfg.estimate_gb(), 5.4);
        for budget in [68 * GB / 10, 7 * GB, 72 * GB / 10] {
            assert_eq!(cfg.fit(budget, "ampere"), "fits");
        }
        cfg.rr = true;
        assert_eq!(cfg.fit(7 * GB, "ampere"), "fits");
        assert_eq!(cfg.fit(68 * GB / 10, "ampere"), "tight");
        cfg.fg = 2;
        assert_eq!(cfg.fit(7 * GB, "ampere"), "tight");
        assert_eq!(cfg.fit(145 * GB / 10, "ada"), "fits");
        cfg.warp = true;
        assert_eq!(cfg.estimate_gb(), 7.0);
        assert_eq!(cfg.fit(7 * GB, "ampere"), "over");
        assert_eq!(cfg.fit(7 * GB + 1, "ampere"), "tight");
        assert_eq!(cfg.fit(101 * GB / 10, "ampere"), "fits");
        assert_eq!(cfg.fit(145 * GB / 10, "ada"), "fits");

        let mut x = Config { console: Console::SeriesX, output: (2560, 1440), ..Default::default() };
        assert_eq!(x.estimate_gb(), 6.2);
        assert_eq!(x.fit(7 * GB, "ampere"), "fits");
        x.output = (3840, 2160);
        assert_eq!(x.estimate_gb(), 6.8);
        assert_eq!(x.fit(7 * GB, "ampere"), "tight");
        x.neural = true;
        for (fg, estimate) in [(1, 7.6), (2, 8.05), (3, 8.2), (4, 8.35)] {
            x.fg = fg;
            assert_eq!(x.estimate_gb(), estimate);
        }
    }

    #[test]
    fn adapter_families_and_heavy_presets_are_separate_from_memory_cost() {
        for (name, arch) in [
            ("NVIDIA GeForce RTX 2080 Ti", "turing"),
            ("NVIDIA TITAN RTX", "turing"),
            ("GeForce GTX 1660 SUPER", "turing"),
            ("NVIDIA GeForce RTX 3070 Laptop GPU", "ampere"),
            ("GeForce RTX 4070", "ada"),
            ("geforce rtx5090", "blackwell"),
            ("NVIDIA RTX A4000", "ampere"),
            ("NVIDIA RTX 5000 Ada Generation", "ada"),
            ("NVIDIA RTX PRO 6000 Blackwell Workstation Edition", "blackwell"),
            ("AMD Radeon RX 6800 XT", "rdna2"),
            ("AMD Radeon RX 640", "unknown"),
            ("Radeon RX 640 4GB", "unknown"),
            ("Radeon RX 790", "unknown"),
            ("Radeon RX 90700", "unknown"),
            ("Radeon RX7900XTX", "rdna3"),
            ("AMD Radeon RX 7900 XTX", "rdna3"),
            ("AMD Radeon RX 9070 XT", "rdna4"),
            ("Intel(R) Arc(TM) A770 Graphics", "arc"),
            ("Intel Arc B580", "arc"),
            ("Microsoft Basic Display Adapter", "unknown"),
        ] {
            assert_eq!(architecture(name), arch, "{name}");
            let mut cfg = Config::default();
            let base = cfg.estimate_gb();
            for preset in ["K", "L", "M"] {
                cfg.preset = Some(preset.into());
                let heavy = preset != "K" && matches!(arch, "turing" | "ampere");
                assert_eq!(cfg.heavy_preset(arch), heavy);
                assert_eq!(cfg.fit(101 * GB / 10, arch), if heavy { "tight" } else { "fits" });
                assert_eq!(cfg.fit(5 * GB, arch), "over");
                assert_eq!(cfg.estimate_gb(), base);
                cfg.rr = true;
                assert!(!cfg.heavy_preset(arch));
                assert_eq!(cfg.fit(101 * GB / 10, arch), "fits");
                cfg.rr = false;
            }
        }
    }

    fn usage(used: u64, budget: u64) -> Option<Usage> {
        Some(Usage { used, budget })
    }

    /// A healthy GPU-bound frame on a 16 GB card with plenty of RAM.
    fn healthy() -> AdvisorSample {
        AdvisorSample {
            fps: Some(55.0),
            gpu_busy: Some(97.0),
            vram: usage(9 * GB, 15 * GB),
            shared: usage(GB / 2, 16 * GB),
            pressure_level: 0,
            commit_left: Some(20 * GB),
            compiling: 0,
            startup: false,
            cap: None,
            neural_rendering: false,
            ray_reconstruction: false,
            frame_generation: true,
        }
    }

    /// Steady at a 60 FPS cap, the GPU half busy.
    fn capped() -> AdvisorSample {
        AdvisorSample { cap: Some(60), fps: Some(60.0), gpu_busy: Some(50.0), ..healthy() }
    }

    /// Which alerts' problems `s` has.
    fn on(s: &AdvisorSample) -> [bool; KINDS.len()] {
        conditions(s).map(|c| c.is_some())
    }

    /// Causes for the problems `on` names, as a sample would give.
    fn causes(on: [bool; KINDS.len()]) -> [Option<Cause>; KINDS.len()] {
        let [vram, memory, shared, shaders] = on;
        [
            vram.then_some(Cause::Vram { usage: usage(15 * GB, 15 * GB), fix: VramFix::TextureDetail }),
            memory.then_some(Cause::LowCommit { left: GB }),
            shared.then_some(Cause::SharedFull { usage: Usage { used: 15 * GB, budget: 16 * GB } }),
            shaders.then_some(Cause::Shaders { left: 50 }),
        ]
    }

    #[test]
    fn diagnose_names_every_limiter_in_priority_order() {
        let s = healthy();
        assert_eq!(diagnose(&s), Diagnosis::GpuBound { busy: 97.0, fix: GpuFix::Resolution });
        let nr = AdvisorSample { neural_rendering: true, ..s };
        assert_eq!(diagnose(&nr), Diagnosis::GpuBound { busy: 97.0, fix: GpuFix::NeuralRendering });
        let no_fg = AdvisorSample { frame_generation: false, ..s };
        assert_eq!(diagnose(&no_fg), Diagnosis::GpuBound { busy: 97.0, fix: GpuFix::FrameGeneration });
        let cpu = AdvisorSample { gpu_busy: Some(54.0), frame_generation: false, ..s };
        assert_eq!(diagnose(&cpu), Diagnosis::CpuBound { busy: 54.0, frame_generation: false });
        assert!(diagnose(&cpu).summary().contains("enable Frame Gen"));
        let cpu_fg = AdvisorSample { gpu_busy: Some(54.0), ..s };
        assert!(diagnose(&cpu_fg).summary().contains("close background apps"));
        let capped = AdvisorSample { cap: Some(60), fps: Some(59.4), gpu_busy: Some(40.0), ..s };
        assert_eq!(diagnose(&capped), Diagnosis::FrameCap { cap: 60 });
        let under_cap = AdvisorSample { cap: Some(60), fps: Some(50.0), ..s };
        assert!(matches!(diagnose(&under_cap), Diagnosis::GpuBound { .. }));
        // Ten pipelines are the limiter even at the cap; four only below it.
        let compiling = AdvisorSample { compiling: 10, ..capped };
        assert_eq!(diagnose(&compiling), Diagnosis::CompilingShaders { left: 10 });
        assert_eq!(diagnose(&AdvisorSample { compiling: 4, ..capped }), Diagnosis::FrameCap { cap: 60 });
        let dipping = AdvisorSample { compiling: 4, fps: Some(40.0), ..capped };
        assert_eq!(diagnose(&dipping), Diagnosis::CompilingShaders { left: 4 });
        let shared = AdvisorSample { shared: usage(15 * GB, 16 * GB), ..compiling };
        assert_eq!(diagnose(&shared), Diagnosis::LowMemory { left: GB, shared: true });
        let commit = AdvisorSample { commit_left: Some(GB + GB / 2), ..shared };
        assert_eq!(diagnose(&commit), Diagnosis::LowMemory { left: GB + GB / 2, shared: false });
        // Past its budget the card spills whatever the frame rate.
        let vram = AdvisorSample { vram: usage(15 * GB + 1, 15 * GB), ..commit };
        assert_eq!(diagnose(&vram), Diagnosis::VramFull { usage: vram.vram, fix: VramFix::TextureDetail });
        let pressure = AdvisorSample { pressure_level: 2, ..s };
        assert!(matches!(diagnose(&pressure), Diagnosis::VramFull { .. }));
        let level_one = AdvisorSample { pressure_level: 1, ..s };
        assert!(matches!(diagnose(&level_one), Diagnosis::GpuBound { .. }));
        let unknown = AdvisorSample { gpu_busy: None, ..s };
        assert_eq!(diagnose(&unknown), Diagnosis::Measuring);
        let nan = AdvisorSample { gpu_busy: Some(f32::NAN), ..s };
        assert_eq!(diagnose(&nan), Diagnosis::Measuring);
    }

    #[test]
    fn thresholds_sit_where_the_design_puts_them() {
        let s = healthy();
        // Streaming pressure lowers the threshold only while frames suffer.
        for (pressure_level, percent) in [(0, 98), (1, 95)] {
            let at = AdvisorSample { pressure_level, vram: usage(percent * GB, 100 * GB), fps: Some(44.9), ..s };
            let under = AdvisorSample { vram: usage(percent * GB - 1, 100 * GB), ..at };
            assert!(vram_full(&at) && !vram_full(&under));
            assert!(!vram_full(&AdvisorSample { fps: Some(45.0), ..at }));
            assert!(!vram_full(&AdvisorSample { fps: None, ..at }));
        }
        assert!(vram_full(&AdvisorSample { vram: usage(100 * GB + 1, 100 * GB), fps: Some(60.0), ..s }));
        assert!(!vram_full(&AdvisorSample { vram: usage(100 * GB, 100 * GB), fps: Some(60.0), ..s }));
        // Capped, the frames suffer under 90% of the cap.
        assert!(impaired(&AdvisorSample { cap: Some(60), fps: Some(53.9), ..s }));
        assert!(!impaired(&AdvisorSample { cap: Some(60), fps: Some(54.0), ..s }));
        assert!(!impaired(&AdvisorSample { cap: Some(30), fps: Some(30.0), ..s }));
        // Under 2 GB of commit headroom is low.
        assert!(low_commit(&AdvisorSample { commit_left: Some(2 * GB - 1), ..s }).is_some());
        assert!(low_commit(&AdvisorSample { commit_left: Some(2 * GB), ..s }).is_none());
        assert!(low_commit(&AdvisorSample { commit_left: None, ..s }).is_none());
        // 90% of the shared budget is full; unknown is never full.
        assert!(shared_full(&AdvisorSample { shared: usage(9 * GB, 10 * GB), ..s }).is_some());
        assert!(shared_full(&AdvisorSample { shared: usage(9 * GB - 1, 10 * GB), ..s }).is_none());
        assert!(shared_full(&AdvisorSample { shared: None, ..s }).is_none());
        // Heavy compilation: twenty pipelines, or ten while the frames
        // suffer, out of the startup hold.
        assert_eq!(on(&AdvisorSample { compiling: 20, ..s }), [false, false, false, true]);
        assert_eq!(on(&AdvisorSample { compiling: 19, ..s }), [false; KINDS.len()]);
        assert_eq!(on(&AdvisorSample { compiling: 10, fps: Some(30.0), ..s }), [false, false, false, true]);
        assert_eq!(on(&AdvisorSample { compiling: 9, fps: Some(30.0), ..s }), [false; KINDS.len()]);
        assert_eq!(on(&AdvisorSample { compiling: 500, startup: true, ..s }), [false; KINDS.len()]);
        // GPU-bound from 85% busy.
        assert!(matches!(diagnose(&AdvisorSample { gpu_busy: Some(85.0), ..s }), Diagnosis::GpuBound { .. }));
        assert!(matches!(diagnose(&AdvisorSample { gpu_busy: Some(84.9), ..s }), Diagnosis::CpuBound { .. }));
    }

    #[test]
    fn healthy_cpu_gpu_and_capped_frames_never_raise_an_alert() {
        let s = healthy();
        for sample in [
            s,
            AdvisorSample { gpu_busy: Some(30.0), ..s },
            AdvisorSample { cap: Some(30), fps: Some(30.0), ..s },
            AdvisorSample { compiling: 5, ..s },
            AdvisorSample { compiling: 15, ..s },
        ] {
            assert_eq!(on(&sample), [false; KINDS.len()], "{sample:?}");
            let mut alerts = Alerts::default();
            let t0 = Instant::now();
            for n in 0..60 {
                for mode in [Mode::Auto, Mode::Always] {
                    assert_eq!(alerts.step(t0 + TICK * n, conditions(&sample), mode), None);
                }
            }
        }
    }

    #[test]
    fn a_dip_below_a_30_fps_cap_needs_pressure_or_very_little_headroom() {
        let dip = AdvisorSample {
            cap: Some(30),
            fps: Some(26.5),
            vram: usage(69 * GB / 10, 71 * GB / 10),
            ..healthy()
        };
        assert!(impaired(&dip));
        assert!(!vram_full(&dip));
        assert!(!matches!(diagnose(&dip), Diagnosis::VramFull { .. }));
        assert_eq!(on(&dip), [false; KINDS.len()]);
        assert!(vram_full(&AdvisorSample { pressure_level: 1, ..dip }));
        assert!(vram_full(&AdvisorSample { vram: usage(7 * GB, 71 * GB / 10), ..dip }));
        for fps in [Some(30.0), Some(26.5), None] {
            assert!(vram_full(&AdvisorSample { fps, pressure_level: 2, ..dip }));
            assert!(vram_full(&AdvisorSample { fps, vram: usage(71 * GB / 10 + 1, 71 * GB / 10), ..dip }));
        }
    }

    #[test]
    fn steady_capped_frames_with_a_full_card_or_a_few_pipelines_stay_fps_cap() {
        let s = capped();
        let mut cases = Vec::new();
        for pressure_level in [0, 1] {
            // 96% of the budget, and right at it.
            for used in [(14.4 * GB as f64) as u64, 15 * GB] {
                cases.push(AdvisorSample { vram: usage(used, 15 * GB), pressure_level, ..s });
            }
        }
        for compiling in [1, 2, 3] {
            cases.push(AdvisorSample { compiling, ..s });
            cases.push(AdvisorSample { compiling, vram: usage((14.4 * GB as f64) as u64, 15 * GB), ..s });
        }
        for sample in cases {
            assert_eq!(diagnose(&sample), Diagnosis::FrameCap { cap: 60 }, "{sample:?}");
            assert_eq!(on(&sample), [false; KINDS.len()], "{sample:?}");
            let mut alerts = Alerts::default();
            let t0 = Instant::now();
            for n in 0..60 {
                assert_eq!(alerts.step(t0 + TICK * n, conditions(&sample), Mode::Auto), None, "{sample:?}");
            }
        }
        // At 96%, a dip with streaming pressure is a problem.
        let dipping = AdvisorSample { vram: usage(144 * GB / 10, 15 * GB), pressure_level: 1, fps: Some(41.0), ..s };
        assert!(matches!(diagnose(&dipping), Diagnosis::VramFull { .. }));
        assert_eq!(on(&dipping), [true, false, false, false]);
    }

    /// Steps `alerts` every tick from `from` for `ticks`, `on` throughout.
    fn run(alerts: &mut Alerts, from: Instant, ticks: u32, on: [bool; KINDS.len()], mode: Mode) -> Vec<Option<AlertKind>> {
        (0..ticks).map(|n| alerts.step(from + TICK * n, causes(on), mode)).collect()
    }

    #[test]
    fn an_alert_shows_after_five_sustained_seconds_and_clears_after_three() {
        let t0 = Instant::now();
        let mut alerts = Alerts::default();
        let vram = [true, false, false, false];
        let shown = run(&mut alerts, t0, 11, vram, Mode::Auto);
        // Ten ticks (4.5 s) shown nothing; the eleventh, at 5 s, the alert.
        assert!(shown[..10].iter().all(Option::is_none));
        assert_eq!(shown[10], Some(AlertKind::Vram));
        // Recovery: still shown for less than three seconds without it.
        let t1 = t0 + TICK * 11;
        let shown = run(&mut alerts, t1, 7, [false; KINDS.len()], Mode::Auto);
        assert!(shown[..6].iter().all(|s| *s == Some(AlertKind::Vram)), "{shown:?}");
        assert_eq!(shown[6], None);
        assert!(alerts.tracks.iter().all(|t| t.cause.is_none()));
    }

    #[test]
    fn recovered_alert_waits_out_cooldown_then_sustains_again_even_after_pause() {
        let full = AdvisorSample { pressure_level: 2, ..healthy() };
        let t0 = Instant::now();
        let recovering = t0 + SUSTAIN + TICK;
        let cleared = recovering + RECOVER;
        let until = cleared + Duration::from_secs(180);
        for mode in [Mode::Auto, Mode::Always] {
            let mut alerts = Alerts::default();
            assert_eq!(alerts.step(t0, conditions(&full), mode), None);
            assert_eq!(alerts.step(t0 + SUSTAIN, conditions(&full), mode), Some(AlertKind::Vram));
            assert_eq!(alerts.step(recovering, conditions(&healthy()), mode), Some(AlertKind::Vram));
            assert_eq!(alerts.step(cleared, conditions(&healthy()), mode), None);
            alerts.pause();
            for now in [cleared + TICK, cleared + TICK + SUSTAIN, until - TICK] {
                assert_eq!(alerts.step(now, conditions(&full), mode), None);
                assert_eq!(alerts.tracks[AlertKind::Vram as usize].on_since, None);
            }
            let diagnosis = diagnose(&full);
            assert!(matches!(diagnosis, Diagnosis::VramFull { .. }));
            if mode == Mode::Always {
                let bar = alerts.banner(mode, &diagnosis).unwrap();
                assert_eq!(bar.rows[0].spans[1].text, diagnosis.summary());
            } else {
                assert_eq!(alerts.banner(mode, &diagnosis), None);
            }
            assert_eq!(alerts.step(until, conditions(&full), mode), None);
            assert_eq!(alerts.step(until + SUSTAIN - TICK, conditions(&full), mode), None);
            assert_eq!(alerts.step(until + SUSTAIN, conditions(&full), mode), Some(AlertKind::Vram));
        }
    }

    #[test]
    fn another_kind_can_alert_during_vram_cooldown() {
        let mut alerts = Alerts::default();
        let t0 = Instant::now();
        run(&mut alerts, t0, 11, [true, false, false, false], Mode::Auto);
        run(&mut alerts, t0 + TICK * 11, 7, [false; KINDS.len()], Mode::Auto);
        let shown = run(&mut alerts, t0 + TICK * 18, 11, [true, true, false, false], Mode::Auto);
        assert_eq!(shown[10], Some(AlertKind::Memory));
    }

    #[test]
    fn a_recovering_alert_keeps_saying_what_raised_it() {
        let t0 = Instant::now();
        let mut alerts = Alerts::default();
        // RAM and pagefile run low; the shared GPU memory is fine.
        let low = AdvisorSample { commit_left: Some((1.4 * GB as f64) as u64), ..healthy() };
        for n in 0..11 {
            alerts.step(t0 + TICK * n, conditions(&low), Mode::Auto);
        }
        assert_eq!(alerts.shown, Some(AlertKind::Memory));
        let said = alerts.banner(Mode::Auto, &diagnose(&low)).unwrap().rows[0].spans[0].text.clone();
        assert!(said.starts_with("LOW MEMORY (1.4 GB RAM + pagefile left)"), "{said}");
        // Solved: while the alert clears it says the same, never something
        // made of the healthy sample's figures.
        let fine = healthy();
        for n in 11..17 {
            assert_eq!(alerts.step(t0 + TICK * n, conditions(&fine), Mode::Auto), Some(AlertKind::Memory));
            let banner = alerts.banner(Mode::Auto, &diagnose(&fine)).unwrap();
            assert_eq!(banner.rows[0].spans[0].text, said);
        }
        assert_eq!(alerts.step(t0 + TICK * 17, conditions(&fine), Mode::Auto), None);
        // A cause that holds again replaces the figures it says.
        let lower = AdvisorSample { commit_left: Some(GB / 2), ..healthy() };
        let mut alerts = Alerts::default();
        for n in 0..11 {
            alerts.step(t0 + TICK * n, conditions(&low), Mode::Auto);
        }
        alerts.step(t0 + TICK * 11, conditions(&lower), Mode::Auto);
        let banner = alerts.banner(Mode::Auto, &diagnose(&lower)).unwrap();
        assert!(banner.rows[0].spans[0].text.starts_with("LOW MEMORY (0.5 GB"));
    }

    #[test]
    fn a_new_memory_cause_must_sustain_while_the_previous_one_recovers() {
        let mut alerts = Alerts::default();
        let t0 = Instant::now();
        let low = AdvisorSample { commit_left: Some(GB), ..healthy() };
        let shared = AdvisorSample { shared: usage(15 * GB, 16 * GB), commit_left: None, ..healthy() };
        for n in 0..11 {
            alerts.step(t0 + TICK * n, conditions(&low), Mode::Auto);
        }
        for n in 11..=21 {
            let expected = match n {
                11..=16 => Some(AlertKind::Memory),
                17..=20 => None,
                _ => Some(AlertKind::SharedMemory),
            };
            assert_eq!(alerts.step(t0 + TICK * n, conditions(&shared), Mode::Auto), expected);
        }
        let banner = alerts.banner(Mode::Auto, &diagnose(&shared));
        alerts.step(t0 + TICK * 22, conditions(&healthy()), Mode::Auto);
        assert_eq!(alerts.banner(Mode::Auto, &diagnose(&healthy())), banner);
    }

    #[test]
    fn pressure_and_recovery_keep_the_last_valid_vram_reading() {
        let mut alerts = Alerts::default();
        let t0 = Instant::now();
        let full = AdvisorSample { vram: usage(16 * GB, 15 * GB), ..healthy() };
        for n in 0..11 {
            alerts.step(t0 + TICK * n, conditions(&full), Mode::Auto);
        }
        let banner = alerts.banner(Mode::Auto, &diagnose(&full)).unwrap();
        let nr = AdvisorSample { vram: None, pressure_level: 2, neural_rendering: true, ..full };
        alerts.step(t0 + TICK * 11, conditions(&nr), Mode::Auto);
        assert_eq!(
            alerts.tracks[AlertKind::Vram as usize].cause,
            Some(Cause::Vram { usage: full.vram, fix: VramFix::NeuralRendering })
        );
        for (n, pressure_level) in [(12, 0), (13, 2), (14, 0), (19, 0)] {
            let sample = AdvisorSample { vram: None, pressure_level, ..healthy() };
            alerts.step_sample(t0 + TICK * n, &sample, Mode::Auto);
            assert_eq!(alerts.banner(Mode::Auto, &diagnose(&sample)).as_ref(), Some(&banner));
        }
    }

    #[test]
    fn figures_dxgi_did_not_give_are_not_made_up() {
        let s = AdvisorSample { vram: None, shared: None, pressure_level: 2, ..healthy() };
        assert_eq!(diagnose(&s), Diagnosis::VramFull { usage: None, fix: VramFix::TextureDetail });
        let [vram, memory, shared, _] = conditions(&s);
        assert_eq!(vram, Some(Cause::Vram { usage: None, fix: VramFix::TextureDetail }));
        assert_eq!((memory, shared), (None, None));
        let d = diagnose(&s);
        for text in alert_lines(vram.unwrap()).into_iter().chain([d.summary(), d.short()]) {
            assert!(!text.contains("0.0"), "{text}");
        }
        assert_eq!(d.summary(), "VRAM FULL - lower Texture detail or DLSS");
        assert_eq!(d.short(), "VRAM full");
        assert!(alert_lines(vram.unwrap())[0].starts_with("VRAM NEARLY FULL - FPS drops"));
        // Without figures and without pressure nothing is full.
        let quiet = AdvisorSample { vram: None, shared: None, fps: Some(10.0), ..healthy() };
        assert_eq!(on(&quiet), [false; KINDS.len()]);
    }

    #[test]
    fn heavy_shader_compilation_shows_after_three_seconds() {
        let t0 = Instant::now();
        let mut alerts = Alerts::default();
        let shown = run(&mut alerts, t0, 7, [false, false, false, true], Mode::Auto);
        assert!(shown[..6].iter().all(Option::is_none));
        assert_eq!(shown[6], Some(AlertKind::Shaders));
    }

    #[test]
    fn a_pause_in_presenting_never_counts_towards_an_alert() {
        let t0 = Instant::now();
        let mut alerts = Alerts::default();
        run(&mut alerts, t0, 9, [true, false, false, false], Mode::Auto);
        alerts.pause();
        // Seconds later the problem has to last its five seconds again.
        let shown = run(&mut alerts, t0 + TICK * 30, 11, [true, false, false, false], Mode::Auto);
        assert!(shown[..10].iter().all(Option::is_none), "{shown:?}");
        assert_eq!(shown[10], Some(AlertKind::Vram));
        // A shown alert stays through a pause.
        alerts.pause();
        assert_eq!(alerts.step(t0 + TICK * 60, causes([true, false, false, false]), Mode::Auto), Some(AlertKind::Vram));
    }

    #[test]
    fn one_sample_spikes_never_flicker() {
        let t0 = Instant::now();
        let mut alerts = Alerts::default();
        // A spike every other tick never lasts: nothing shows.
        for n in 0..100 {
            let on = [n % 2 == 0, n % 3 == 0, false, n % 2 == 1];
            assert_eq!(alerts.step(t0 + TICK * n, causes(on), Mode::Auto), None, "tick {n}");
        }
        // Shown, a single calm sample in the problem does not clear it.
        let t1 = t0 + TICK * 100;
        let mut alerts = Alerts::default();
        run(&mut alerts, t1, 11, [true, false, false, false], Mode::Auto);
        for n in 11..60 {
            let on = [n % 4 != 0, false, false, false];
            assert_eq!(alerts.step(t1 + TICK * n, causes(on), Mode::Auto), Some(AlertKind::Vram), "tick {n}");
        }
    }

    #[test]
    fn the_highest_priority_active_alert_shows() {
        let t0 = Instant::now();
        let mut alerts = Alerts::default();
        // Shaders first, then the card's memory joins and outlasts it.
        run(&mut alerts, t0, 7, [false, false, false, true], Mode::Auto);
        let shown = run(&mut alerts, t0 + TICK * 7, 11, [true, false, false, true], Mode::Auto);
        assert_eq!(shown[0], Some(AlertKind::Shaders));
        assert_eq!(shown[10], Some(AlertKind::Vram));
    }

    #[test]
    fn dismissing_hides_alerts_for_the_session_in_auto() {
        let t0 = Instant::now();
        let mut alerts = Alerts::default();
        // Nothing shown: the key is the title's.
        assert!(!alerts.hotkey(Mode::Auto));
        run(&mut alerts, t0, 11, [true, false, false, false], Mode::Auto);
        assert_eq!(alerts.shown, Some(AlertKind::Vram));
        assert!(alerts.hotkey(Mode::Auto));
        assert_eq!(alerts.shown, None);
        // Not again this session, whatever comes.
        let shown = run(&mut alerts, t0 + TICK * 11, 40, [true, true, true, true], Mode::Auto);
        assert!(shown.iter().all(Option::is_none));
        assert!(!alerts.hotkey(Mode::Auto));
        assert!(!alerts.hotkey(Mode::Off));
    }

    #[test]
    fn always_shows_the_bar_and_the_key_toggles_it() {
        let s = healthy();
        let d = diagnose(&s);
        let mut alerts = Alerts::default();
        let t0 = Instant::now();
        alerts.step(t0, conditions(&s), Mode::Always);
        let bar = alerts.banner(Mode::Always, &d).expect("the bar");
        assert_eq!(bar.rows.len(), 1);
        assert_eq!(bar.rows[0].spans[0].text, "Limiter:");
        assert_eq!(bar.rows[0].spans[1].text, d.summary());
        assert_eq!(alerts.banner(Mode::Auto, &d), None);
        assert_eq!(alerts.banner(Mode::Off, &d), None);
        assert!(alerts.hotkey(Mode::Always));
        assert_eq!(alerts.banner(Mode::Always, &d), None);
        // Hidden, alerts stay hidden too.
        let full = AdvisorSample { pressure_level: 3, ..s };
        let shown: Vec<_> = (0..20).map(|n| alerts.step(t0 + TICK * n, conditions(&full), Mode::Always)).collect();
        assert!(shown.iter().all(Option::is_none));
        assert!(alerts.hotkey(Mode::Always));
        // Shown again, the alert takes the bar's place.
        assert_eq!(alerts.step(t0 + TICK * 20, conditions(&full), Mode::Always), Some(AlertKind::Vram));
        let banner = alerts.banner(Mode::Always, &diagnose(&full)).unwrap();
        assert_eq!(banner.rows.len(), 3);
        assert!(banner.rows[0].spans[0].text.starts_with("VRAM NEARLY FULL (9.0 / 15.0 GB)"));
    }

    #[test]
    fn off_never_shows_but_keeps_tracking() {
        let t0 = Instant::now();
        let mut alerts = Alerts::default();
        let shown = run(&mut alerts, t0, 20, [true, true, true, true], Mode::Off);
        assert!(shown.iter().all(Option::is_none));
        let s = AdvisorSample { pressure_level: 4, ..healthy() };
        assert_eq!(alerts.banner(Mode::Off, &diagnose(&s)), None);
        // Switched to auto mid-problem, it shows at the next sample.
        assert_eq!(alerts.step(t0 + TICK * 20, causes([true, false, false, false]), Mode::Auto), Some(AlertKind::Vram));
    }

    #[test]
    fn mode_follows_the_setting_values() {
        assert_eq!(Mode::from_setting(None), Mode::Auto);
        assert_eq!(Mode::from_setting(Some(1.0)), Mode::Auto);
        assert_eq!(Mode::from_setting(Some(2.0)), Mode::Always);
        assert_eq!(Mode::from_setting(Some(0.0)), Mode::Off);
        for mode in [Mode::Auto, Mode::Always, Mode::Off] {
            assert_eq!(Mode::from_u8(mode as u8), mode);
        }
    }

    #[test]
    fn vram_advice_names_only_enabled_features_and_always_offers_texture_detail() {
        let max = 99_999 * GB / 10;
        for (neural_rendering, ray_reconstruction, fix) in [
            (false, false, VramFix::TextureDetail),
            (false, true, VramFix::RayReconstruction),
            (true, false, VramFix::NeuralRendering),
            (true, true, VramFix::NeuralRendering),
        ] {
            for vram in [usage(max, max), None] {
                let s = AdvisorSample { vram, pressure_level: 2, neural_rendering, ray_reconstruction, ..healthy() };
                let d = diagnose(&s);
                assert_eq!(d, Diagnosis::VramFull { usage: vram, fix });
                let cause = conditions(&s)[AlertKind::Vram as usize].unwrap();
                assert_eq!(cause, Cause::Vram { usage: vram, fix });
                let lines = alert_lines(cause);
                for line in &lines {
                    assert!(line.is_ascii() && line.len() <= usize::from(ALERT_COLUMNS), "{line}");
                }
                let summary = d.summary();
                let tip = d.tip().unwrap();
                assert!(summary.chars().count() <= SUMMARY_MOST, "{summary}");
                assert!(tip.chars().count() <= 30, "{tip}");
                for text in [lines[1].as_str(), &summary, tip] {
                    assert!(text.contains("Texture detail"), "{text}");
                    assert_eq!(text.contains("Neural Rendering") || text.contains("NR"), neural_rendering, "{text}");
                    assert_eq!(
                        text.contains("Ray Reconstruction") || text.contains("RR"),
                        ray_reconstruction && !neural_rendering,
                        "{text}"
                    );
                }
            }
        }
    }

    #[test]
    fn alert_copy_matches_the_design_and_fits() {
        let vram = Cause::Vram { usage: usage(146 * GB / 10, 148 * GB / 10), fix: VramFix::TextureDetail };
        assert_eq!(
            alert_lines(vram),
            [
                "VRAM NEARLY FULL (14.6 / 14.8 GB) - FPS drops, stutters & slow/blurry textures".to_owned(),
                "Fix: Press F10 -> lower Texture detail, lower DLSS mode, or lower resolution".to_owned(),
                format!("{DISMISS_KEY} to dismiss  |  F10 -> HDR & FX -> Perf Alerts to disable"),
            ]
        );
        let low = Cause::LowCommit { left: (1.4 * GB as f64) as u64 };
        assert_eq!(alert_lines(low)[0], "LOW MEMORY (1.4 GB RAM + pagefile left) - risk of heavy stutters or crash");
        let shared = Cause::SharedFull { usage: Usage { used: 15 * GB, budget: 16 * GB } };
        assert!(alert_lines(shared)[0].starts_with("GPU SHARED MEMORY NEARLY FULL (15.0 / 16.0 GB)"));
        let shaders = Cause::Shaders { left: 42 };
        assert_eq!(alert_lines(shaders)[0], "PREPARING PIPELINES (42 left) - brief stutters or pop-in possible");
        // The largest figures still fit the banner.
        let big = Usage { used: 99_999 * GB / 10, budget: 99_999 * GB / 10 };
        for cause in [
            vram,
            low,
            shared,
            shaders,
            Cause::SharedFull { usage: big },
            Cause::LowCommit { left: GB },
            Cause::Shaders { left: u64::MAX },
        ] {
            for line in alert_lines(cause) {
                assert!(line.chars().count() <= usize::from(ALERT_COLUMNS), "{line}");
                assert!(line.is_ascii(), "{line}");
            }
        }
    }

    #[test]
    fn limiter_texts_fit_the_f9_and_f10_rows() {
        let s = healthy();
        let fix = VramFix::TextureDetail;
        let mut cases = vec![Diagnosis::Measuring, Diagnosis::VramFull { usage: None, fix }];
        for busy in [0.0, 9.0, 54.0, 84.9, 85.0, 99.9, 100.0] {
            for fix in [GpuFix::NeuralRendering, GpuFix::FrameGeneration, GpuFix::Resolution] {
                cases.push(Diagnosis::GpuBound { busy, fix });
            }
            cases.push(Diagnosis::CpuBound { busy, frame_generation: false });
            cases.push(Diagnosis::CpuBound { busy, frame_generation: true });
        }
        // Figures up to four digits of GB.
        for bytes in [0, GB / 3, 15 * GB, 99 * GB + GB * 9 / 10, 128 * GB, 99_999 * GB / 10] {
            cases.push(Diagnosis::VramFull { usage: usage(bytes, bytes), fix });
            cases.push(Diagnosis::LowMemory { left: bytes, shared: false });
            cases.push(Diagnosis::LowMemory { left: bytes, shared: true });
        }
        cases.extend([1, 42, 99_999, 999_999, u64::MAX].map(|left| Diagnosis::CompilingShaders { left }));
        cases.extend([20, 30, 40, 60, 240].map(|cap| Diagnosis::FrameCap { cap }));
        cases.push(diagnose(&s));
        for d in cases {
            let summary = d.summary();
            // F10 and the bar: "Limiter:" then the summary.
            assert!(summary.chars().count() <= SUMMARY_MOST, "{summary}");
            // F9: "limiter" and the figure in 30 columns, the tip alone.
            assert!(d.short().chars().count() <= 21, "{}", d.short());
            assert!(d.tip().is_none_or(|t| t.chars().count() <= 30), "{:?}", d.tip());
            for text in [summary, d.short()] {
                assert!(text.is_ascii(), "{text}");
            }
        }
        // A 128 GB card fits with room to spare.
        let big = Diagnosis::VramFull { usage: usage(1279 * GB / 10, 128 * GB), fix }.summary();
        assert_eq!(big, "VRAM FULL (127.9/128.0 GB) - lower Texture detail or DLSS");
        assert!(big.chars().count() + 4 <= SUMMARY_MOST);
        assert_eq!(
            Diagnosis::VramFull { usage: usage(146 * GB / 10, 148 * GB / 10), fix }.summary(),
            "VRAM FULL (14.6/14.8 GB) - lower Texture detail or DLSS"
        );
        assert_eq!(Diagnosis::CompilingShaders { left: 42 }.summary(), "Preparing pipelines (42 left)");
        assert_eq!(Diagnosis::CompilingShaders { left: 42 }.short(), "42 pipelines left");
        // Under the highest cap F10 offers, raising it helps; at it, not.
        assert_eq!(Diagnosis::FrameCap { cap: 30 }.summary(), "FPS cap (30 FPS) - raise cap in F10");
        assert_eq!(Diagnosis::FrameCap { cap: 30 }.tip(), Some("raise the cap in F10"));
        for cap in [HIGHEST_CAP, 240] {
            let d = Diagnosis::FrameCap { cap };
            assert!(!d.summary().contains("raise") && !d.tip().unwrap().contains("raise"), "{}", d.summary());
        }
        assert_eq!(Diagnosis::FrameCap { cap: 60 }.summary(), "Capped at 60 FPS (F10 -> Frame-rate cap)");
        assert_eq!(
            Diagnosis::CpuBound { busy: 54.0, frame_generation: false }.summary(),
            "CPU (GPU 54% busy) - enable Frame Gen (lower graphics won't help)"
        );
        assert!(Diagnosis::VramFull { usage: None, fix }.is_memory());
        assert!(!Diagnosis::FrameCap { cap: 60 }.is_memory());
    }

    /// Held by the tests that change the advisor's globals.
    static GLOBALS: Mutex<()> = Mutex::new(());

    #[test]
    fn the_published_summary_moves_the_generation_only_when_it_changes() {
        let _globals = GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
        let d = Diagnosis::GpuBound { busy: 97.0, fix: GpuFix::Resolution };
        publish(Some(d));
        let g = generation();
        publish(Some(d));
        assert_eq!(generation(), g);
        publish(Some(Diagnosis::GpuBound { busy: 96.0, fix: GpuFix::Resolution }));
        assert_ne!(generation(), g);
        assert_eq!(limiter().0, "GPU (96% busy) - lower DLSS mode or resolution");
        publish(None);
        assert_eq!(limiter(), ("measuring...".to_owned(), Tone::Dim));
    }

    #[test]
    fn reset_forgets_the_session_but_not_the_settings() {
        let _globals = GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
        set_mode(Mode::Auto);
        {
            let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
            run(&mut state.alerts, Instant::now(), 11, [true, false, false, false], Mode::Auto);
            assert!(state.alerts.hotkey(Mode::Auto));
        }
        assert!(status().contains("dismissed"));
        reset();
        assert_eq!(status(), "");
        assert_eq!(mode(), Mode::Auto);
        let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!state.alerts.dismissed && state.alerts.shown.is_none() && state.drawn.is_none());
        assert!(state.alerts.tracks.iter().all(|t| !t.active && t.cause.is_none()));
    }
}
