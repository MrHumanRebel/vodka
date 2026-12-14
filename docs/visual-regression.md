# Visual regression checks

Every performance comparison needs a separate rendering check. Faster frames can result from lost draws, missing textures or disabled effects. Keep the timing run free of capture, replay recording, debug layers and shader diagnostics. The timing and visual runs answer different questions.

## Collect three private runs

1. Pin a release executable, an unchanged repeat of that executable and the candidate. Record version, source revision, binary and replacement hashes, GPU, driver, display, settings, seed, input script, camera path, cache state and environment overrides. Record shader and driver cache hits, queue drain and first world timing. Use isolated copies of the save and separate warm caches per build. Keep logs, settings, assets, captures and review images outside Git on the work drive.
2. Use the saved prologue for repeatable scripted shots. Use the same profile, resolution, RT, upscaler, sharpening, frame generation, cap, VSync and camera as the comparison. First verify a normal warm start. Reject a mismatched scene, a missing pass, a dropped draw or indirect execution, or outstanding pipelines in the comparison interval. Record intentional cold-start or low-memory fault reproductions separately. Check the picture even if every pipeline counter looks healthy.
3. For each visual run set the child process variables below. Use a new private directory each time. Capture the final back buffer to include the game's HUD. Leave `LARP_CAPTURE_SCENE` unset unless a separate scene-only check is specifically needed. The developer overlay may be drawn after readback.

```powershell
$env:LARP_CAPTURE = $newDirectory
$env:LARP_CAPTURE_FULLRES = '1'
$env:LARP_CAPTURE_WORLD = '1'
$env:LARP_CAPTURE_WORLD_EVERY = '12'
$env:LARP_LOG = 'info'
```

4. The world anchor is the first frame with at least 500 draws. Retain the log and original frame numbers. Review a contact sheet and match several recognizable shots by event, camera, subject position, animation and lighting. A fixed process age or absolute frame number is insufficient. Use a bounded search around the same event and record offsets. Never crop, register, recolor or warp inputs to hide differences. Reject unmatched shots.
5. For motion, set `LARP_CAPTURE_FRAMES` to a short burst length and create an empty file named `now` inside the capture directory. The trigger schedules a burst starting two presents later. A single numeric value also names an absolute frame. Verify contiguous frame IDs and compare the same event at matching cadence. Align the start of each sequence once, then keep every frame in order. Separate camera movement, duplicate frames and capture stalls from actual rendered motion. Use capture-free frame intervals to assess stutter.
6. Start a fresh process with all capture variables removed for timing. Never include the act of taking or encoding screenshots in FPS results.

## Compare and review

Use Python 3 with NumPy and Pillow. Keep original frames unchanged. Place copies of the selected PNGs in three separate directories with matching names such as `010.png` and `020.png`. Keep a manifest mapping each to the original frame, event, run and settings. Use a fresh output directory per comparison. Add `--sequence` only for an aligned contiguous burst in lexical order.

```powershell
python -B scripts/visual_compare.py --reference $reference --control $repeat --candidate $candidate --out $report --require-metadata
python -B -m unittest discover -s scripts/tests -p test_visual_compare.py
```

For benchmark reviews include a `run.json` in each input directory. Use distinct run IDs, identical settings and matching reference and control executable hashes. Set `ready` only after checking the logs for complete rendering. Put comparable conditions in `settings`, and per-build evidence such as shader inventory and startup counters in separate fields. For example, replace the placeholders below with the actual hashes and settings. The comparator validates the frame hashes, event names and ordering. A motion sequence must have consecutive present numbers on all three runs. Omit `--require-metadata` only for exploratory comparisons or synthetic fixtures.

```json
{
  "run_id": "reference-01",
  "build_sha256": "<64 hex digits>",
  "settings": {"profile": "series-s", "resolution": [1920, 1080]},
  "ready": true,
  "draw_samples": [[5.1, 5267, 0, 0, 0], [10.2, 5876, 0, 0, 0]],
  "require_interval_totals": true,
  "frames": {
    "010.png": {"event": "patrol-car", "present": 1306, "sha256": "<lowercase SHA-256>"}
  }
}
```

Each `draw_samples` row gives elapsed seconds from a common scene anchor, draws per frame, dropped draws per frame, outstanding pipelines and dropped indirect executions per frame, in that order. Include all host summaries covering the comparison window, in time order. Record the initial queue drain and later render-phase batches separately. A clean initial drain alone is insufficient. Keep `ready` false for gaps in coverage, capture errors, known skips or missing effects. The checker rejects nonzero drops or outstanding work even when the manifest says ready. Include `replacements_sha256` for the ordered replacement inventory. The unchanged control must match the reference.

For developer builds with the `replay` feature, retain the full log and put every `render interval totals` line covering the selected window in `intervals.log` beside `run.json`. Keep recording through the first interval report after the last selected frame. Use `require_interval_totals` as shown and verify timestamp coverage by eye. The checker reads these raw counts separately because one missing draw in 60 frames rounds to zero in the normal summary. For older builds without these totals, omit that field and report the weaker coverage. Avoid inferring exact zero loss from rounded samples.

Keep the original timestamps, including their time zones. The capture meter reports once a second. The checker rejects out-of-order intervals, duplicates and gaps of two seconds or more. Such a gap can reflect a real stall or a missing sample. Preserve it for diagnosis. Include an `interval_review` object with `intervals` and `frames` counts from the full selected window to catch truncated evidence at either end.

### Investigating late geometry

Use a fresh private capture directory per run. A replay build records successful graphics pipeline keys in `phase-ready-graphics.txt` when the render phases finish loading. Compare these keys with earlier `capture: requested pipeline still unavailable` entries. The log records up to 128 distinct missing keys per process. A base miss can skip a draw. A quad mask miss can use the base pipeline and change coverage during a fade even if the draw counters stay clean. Flag both for review. Retain the interval counts and inspect the affected scene even when every expected key is present.

To test selective preloading, use `LARP_LAZY_PIPELINES=1` with `LARP_LAZY_DRAWN_REPLAY=1` in the candidate only, keeping lazy mode enabled in the control. This opt-in experiment replays recorded graphics pipelines that have draw or mask history. It requires a populated creation and shader history and respects the preload memory limits. Record the switch separately from graphics settings. Use independent copies of the same starting cache for a performance comparison. Check the selected, unresolved and skipped counts, startup time and memory pressure alongside the first-use results. Keep the feature off by default until matched visual and performance checks pass.

Exit code 2 indicates incomplete input or an error. Exit code 0 means a report was generated. It does not approve the candidate. Check `report.json` for coverage and flags. The side-by-side PNGs show reference, unchanged control and candidate from left to right. The heatmap highlights excess RGB error above the unchanged control. The report includes mean absolute RGB differences, luminance structural similarity, local errors, worst coordinates and optional temporal differences. Keep thresholds fixed across a comparison. They are review aids, especially near moving silhouettes.

Inspect original images, representative matched frames, every flagged region and temporal differences. Check geometry and silhouettes, texture detail, lighting, shadows, reflections, HUD and edge coverage. Verify the unchanged control and test a known visible defect such as an erased patch on a synthetic fixture. Document the evidence paths, findings, exclusions and unresolved differences. A noisy control or mismatched camera requires better capture alignment. Never accept a candidate merely because its errors fit a noisy baseline.

Include driving and city scenes for streaming, a fixed nighttime shoreline and slow pan for water glints, and high-contrast turns for ghosting and Frame Warp edges. Explicitly list untested scenes and hardware. Keep exact byte comparisons for deterministic GPU and CPU replay outputs. Require repeatable performance gains and visual correctness in the affected scenes before enabling any optimization by default.
