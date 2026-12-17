//! Approximate graphics memory in hundredths of a GB, matching src/budget.ts.
//! Unlike the overlay advisor's output steps, the launcher interpolates by pixel
//! count for ultrawides and adds 0.15/0.30/0.45 GB for DLSS Quality/Ultra Quality/Native.
//! This is advice only. Never change launch behavior or the player's FPS cap.
use crate::{Config, hardware::Hardware, settings::Values};
use serde::Serialize;

const TIGHT_MARGIN: u64 = 55;
const MINIMUM_VRAM_ADVICE: &str =
    "Below 8 GB minimum VRAM. Settings are already trimmed as low as possible.";

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Segment {
    pub id: &'static str,
    #[serde(rename = "labelKey")]
    label_key: &'static str,
    gb: f32,
    kind: &'static str,
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Reason {
    key: &'static str,
    params: Vec<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct TrimAction {
    pub key: &'static str,
    pub value: &'static str,
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct ConfigFit {
    pub verdict: &'static str,
    pub estimated_gb: f32,
    pub budget_gb: f32,
    pub total_vram_gb: f32,
    pub arch: String,
    pub segments: Vec<Segment>,
    pub flagged_controls: Vec<&'static str>,
    pub reasons: Vec<Reason>,
    pub trim_actions: Vec<TrimAction>,
}

fn gb(units: u64) -> f32 {
    units as f32 / 100.0
}

// Interpolate by pixel count between 1080p, 1440p and 4K, including wide outputs.
fn output_cost(output: &str) -> u64 {
    let Some((w, h)) = output.split_once('x') else {
        return 0;
    };
    let (Ok(w), Ok(h)) = (w.parse::<u16>(), h.parse::<u16>()) else {
        return 0;
    };
    let pixels = u64::from(w) * u64::from(h);
    let linear = |pixels: u64, cost: u64, span: u64| (pixels * cost + span / 2) / span;
    if pixels <= 3_686_400 {
        linear(pixels.saturating_sub(2_073_600), 50, 1_612_800)
    } else {
        50 + linear(pixels - 3_686_400, 60, 4_608_000)
    }
}

fn measure(hw: &Hardware, config: &Config, values: &Values) -> ConfigFit {
    let opt = &config.launch;
    let value = |key: &str| values.get(key).map_or("default", String::as_str);
    let x = opt.console == "series-x";
    let output = match opt.resolution.as_str() {
        "default" if x => "3840x2160",
        "default" => "1920x1080",
        other => other,
    };
    let nvidia = hw.vendor_id == Some(0x10de)
        || matches!(hw.arch.as_str(), "turing" | "ampere" | "ada" | "blackwell");
    let dlss = nvidia && matches!(value("upscaler"), "dlss" | "default");
    let rr = dlss && value("ray_reconstruction") == "on";
    let mode = match value("upscaler_mode") {
        "default" | "auto" if !x => "quality",
        "native"
            if !x
                && !matches!(
                    output,
                    "1280x720"
                        | "1280x800"
                        | "1664x936"
                        | "1680x1050"
                        | "1920x1080"
                        | "1920x1200"
                        | "2560x1440"
                ) =>
        {
            "quality"
        }
        other => other,
    };
    let fg = match value("frame_generation") {
        "2x" => 45,
        "3x" => 60,
        "4x" => 75,
        _ => 0,
    };
    let mut segments = Vec::new();
    let mut estimate = 0;
    let mut add = |id, label_key, cost, kind| {
        if cost > 0 {
            estimate += cost;
            segments.push(Segment {
                id,
                label_key,
                gb: gb(cost),
                kind,
            });
        }
    };
    add(
        "console",
        if x { "Series X" } else { "Series S" },
        if x { 570 } else { 540 },
        "base",
    );
    add("resolution", "Resolution", output_cost(output), "base");
    if rr {
        add(
            "ray_reconstruction",
            "Ray Reconstruction",
            90,
            "experimental",
        );
    }
    if nvidia
        && value("upscaler") != "off"
        && value("neural_rendering") == "on"
        && !cfg!(target_os = "linux")
    {
        add(
            "neural_rendering",
            "Neural Rendering (DLSS 5)",
            80,
            "experimental",
        );
    }
    add("frame_generation", "Frame generation", fg, "feature");
    if nvidia
        && value("upscaler") != "off"
        && value("frame_warp") == "on"
        && (fg == 0 || matches!(value("frame_generator"), "default" | "dlss"))
    {
        add("frame_warp", "Reflex 2 Frame Warp", 25, "experimental");
    }
    if dlss {
        add(
            "upscaler_mode",
            "Upscaler mode",
            match mode {
                "quality" => 15,
                "ultra quality" => 30,
                "native" => 45,
                _ => 0,
            },
            "feature",
        );
    }

    let total = (hw.vram_bytes.unwrap_or_default() as f64 * 100.0 / 1_073_741_824.0).round() as u64;
    let budget = (total * 88 + 50) / 100;
    let over = budget > 0 && estimate >= budget;
    let tight = budget > 0 && estimate + TIGHT_MARGIN >= budget;
    let mut flagged_controls = Vec::new();
    let mut reasons = Vec::new();
    if tight {
        flagged_controls.extend(
            segments
                .iter()
                .map(|s| s.id)
                .filter(|&id| id != "console" || x),
        );
        reasons.push(Reason {
            key: if over {
                "Estimated VRAM use meets or exceeds the usable budget of {0} GB."
            } else {
                "At most {0} GB of VRAM headroom."
            },
            params: vec![if over {
                gb(budget).to_string()
            } else {
                gb(TIGHT_MARGIN).to_string()
            }],
        });
    }
    // RR uses its own model. A forced INT8 model takes precedence over the SR preset.
    let (control, preset) = match opt.dlss_int8.as_str() {
        "m-int8" | "m-perf" => ("dlssInt8", "M"),
        "l-int8" | "l-perf" => ("dlssInt8", "L"),
        _ => ("dlssPreset", opt.dlss_preset.as_str()),
    };
    let compute = budget > 0
        && dlss
        && !rr
        && matches!(hw.arch.as_str(), "turing" | "ampere")
        && matches!(preset, "M" | "L");
    if compute {
        flagged_controls.push(control);
        reasons.push(Reason {
            key: "DLSS preset {0} is demanding on this GPU. Try preset K.",
            params: vec![preset.into()],
        });
    }
    ConfigFit {
        verdict: if over {
            "over"
        } else if tight || compute {
            "tight"
        } else {
            "fits"
        },
        estimated_gb: gb(estimate),
        budget_gb: gb(budget),
        total_vram_gb: gb(total),
        arch: hw.arch.clone(),
        segments,
        flagged_controls,
        reasons,
        trim_actions: Vec::new(),
    }
}

pub(crate) fn evaluate_config_fit(hw: &Hardware, config: &Config, settings: &Values) -> ConfigFit {
    let mut values = settings.clone();
    #[cfg(target_os = "linux")]
    values.extend(config.linux.pins.clone());
    let mut fit = measure(hw, config, &values);
    if fit.verdict == "fits" {
        return fit;
    }
    let mut next = config.clone();
    let mut actions = Vec::new();
    let mut updated = None;
    for (key, value) in [
        ("neural_rendering", "off"),
        ("ray_reconstruction", "off"),
        ("frame_warp", "off"),
        ("dlssInt8", "off"),
        ("dlssPreset", "default"),
        ("frame_generation", "off"),
        ("upscaler_mode", "performance"),
        ("console", "series-s"),
    ] {
        let current = updated.as_ref().unwrap_or(&fit);
        if current.verdict == "fits" {
            break;
        }
        #[cfg(target_os = "linux")]
        if config.linux.pins.contains_key(key) {
            continue;
        }
        // Stop reducing memory as soon as we're below budget. Only a remaining
        // compute advisory can still require clearing a preset (including after RR).
        if current.verdict != "over" && !matches!(key, "dlssInt8" | "dlssPreset") {
            continue;
        }
        if !current.flagged_controls.contains(&key) {
            continue;
        }
        match key {
            "console" => next.launch.console = value.into(),
            "dlssInt8" => next.launch.dlss_int8 = value.into(),
            "dlssPreset" => next.launch.dlss_preset = value.into(),
            _ => {
                values.insert(key.into(), value.into());
            }
        }
        actions.push(TrimAction { key, value });
        updated = Some(measure(hw, &next, &values));
    }
    // Match Play's first reason, allowing nominal 8 GB cards down to 7.5 GiB.
    if fit.verdict == "over"
        && actions.is_empty()
        && hw
            .vram_bytes
            .is_some_and(|bytes| bytes < 7680 * 1024 * 1024)
    {
        fit.reasons.insert(
            0,
            Reason {
                key: MINIMUM_VRAM_ADVICE,
                params: vec![],
            },
        );
    }
    fit.trim_actions = actions;
    fit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hardware::architecture, settings};

    fn adapter(name: &str, memory: f64) -> Hardware {
        Hardware {
            arch: architecture(Some(name)),
            gpu: Some(name.into()),
            vendor_id: None,
            vram_bytes: (memory > 0.0).then_some((memory * 1_073_741_824.0) as usize),
            logical_cores: 8,
            os: String::new(),
            driver: None,
            driver_version: None,
            additional_adapters: vec![],
        }
    }

    #[test]
    fn shared_launcher_cases() {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../tests/budget-cases.json")).unwrap();
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let hw = adapter(case["gpu"].as_str().unwrap(), case["gb"].as_f64().unwrap());
            let mut config = Config::default();
            config.launch = serde_json::from_value(case["launch"].clone()).unwrap();
            #[cfg(target_os = "linux")]
            config.linux.pins.clear();
            let settings = serde_json::from_value(case["settings"].clone()).unwrap();
            let fit = evaluate_config_fit(&hw, &config, &settings);
            assert_eq!(fit, evaluate_config_fit(&hw, &config, &settings));
            assert_eq!(fit.arch, case["arch"], "{name}");
            assert_eq!(fit.verdict, case["verdict"], "{name}");
            assert_eq!(fit.reasons.is_empty(), fit.verdict == "fits", "{name}");
            assert_eq!(
                fit.estimated_gb,
                case["estimate"].as_f64().unwrap() as f32,
                "{name}"
            );
            assert_eq!(
                fit.budget_gb,
                case["budget"].as_f64().unwrap() as f32,
                "{name}"
            );
            assert_eq!(
                serde_json::json!(fit.flagged_controls),
                case["flagged"],
                "{name}"
            );
            let keys: Vec<_> = fit.trim_actions.iter().map(|a| a.key).collect();
            assert_eq!(serde_json::json!(keys), case["trim"], "{name}");
            assert!(fit.reasons.len() <= 3);
        }
    }

    #[test]
    fn below_minimum_advice_only_when_over_and_out_of_trims() {
        let mut config = Config::default();
        config.launch.console = "series-s".into();
        #[cfg(target_os = "linux")]
        config.linux.pins.clear();
        let hw = adapter("GeForce RTX 2060", 6.0);
        let mut values = Values::from([("texture_detail".into(), "2 levels down".into())]);
        let before = evaluate_config_fit(&hw, &config, &values);
        assert_eq!(before.verdict, "over");
        assert_eq!(before.trim_actions.len(), 1);
        assert_eq!(before.trim_actions[0].key, "upscaler_mode");
        assert_ne!(before.reasons[0].key, MINIMUM_VRAM_ADVICE);

        values.insert("upscaler_mode".into(), "performance".into());
        let after = evaluate_config_fit(&hw, &config, &values);
        assert_eq!(after.verdict, "over");
        assert_eq!((after.estimated_gb, after.budget_gb), (5.4, 5.28));
        assert!(after.trim_actions.is_empty());
        assert_eq!(after.reasons[0].key, MINIMUM_VRAM_ADVICE);
        assert!(after.reasons[0].params.is_empty());
        assert_eq!(after.reasons[1].params, ["5.28"]);

        config.launch.resolution = "7680x4320".into();
        for memory in [7.5, 8.0] {
            let fit = evaluate_config_fit(&adapter("GeForce RTX 3070", memory), &config, &values);
            assert_eq!(fit.verdict, "over");
            assert!(fit.trim_actions.is_empty());
            assert_ne!(fit.reasons[0].key, MINIMUM_VRAM_ADVICE);
        }
    }

    #[test]
    fn trim_order_round_trips_through_the_real_settings_writer() {
        let hw = adapter("GeForce RTX 3070", 8.0);
        let mut config = Config::default();
        config.launch.console = "series-x".into();
        config.launch.dlss_int8 = "m-perf".into();
        config.launch.dlss_preset = "M".into();
        #[cfg(target_os = "linux")]
        config.linux.pins.clear();
        let data = tempfile::tempdir().unwrap();
        let values = Values::from([
            ("ray_reconstruction".into(), "on".into()),
            ("neural_rendering".into(), "on".into()),
            ("frame_warp".into(), "on".into()),
            ("frame_generation".into(), "4x".into()),
            ("upscaler_mode".into(), "native".into()),
            ("frame_rate".into(), "60".into()),
        ]);
        let original = settings::save(data.path(), &values).unwrap();
        let fit = evaluate_config_fit(&hw, &config, &original);
        let keys: Vec<_> = fit.trim_actions.iter().map(|a| a.key).collect();
        assert_eq!(
            keys,
            [
                #[cfg(not(target_os = "linux"))]
                "neural_rendering",
                "ray_reconstruction",
                "frame_warp",
                "dlssInt8",
                "dlssPreset",
                "frame_generation",
                "upscaler_mode",
            ]
        );
        let mut changes = Values::new();
        for action in fit.trim_actions {
            match action.key {
                "console" => config.launch.console = action.value.into(),
                "dlssInt8" => config.launch.dlss_int8 = action.value.into(),
                "dlssPreset" => config.launch.dlss_preset = action.value.into(),
                key => {
                    changes.insert(key.into(), action.value.into());
                }
            }
        }
        let saved = settings::save(data.path(), &changes).unwrap();
        assert_eq!(saved.get("frame_rate"), original.get("frame_rate"));
        for (key, value) in &changes {
            assert_eq!(saved.get(key), Some(value), "{key}");
        }
        let after = evaluate_config_fit(&hw, &config, &saved);
        assert_eq!(config.launch.dlss_int8, "off");
        assert_eq!(config.launch.dlss_preset, "default");
        assert_eq!(config.launch.console, "series-x");
        assert_eq!(after.verdict, "tight");
        assert!(after.trim_actions.is_empty());
    }
}
