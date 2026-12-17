# Visual regression checks

Every performance comparison needs a separate rendering check. Faster frames can result from lost draws, missing textures or disabled effects. Keep the timing run free of capture, replay recording, debug layers and shader diagnostics. The timing and visual runs answer different questions.

## VIrage v1 gate

Python 3.11+ runs the contract and scoring with the standard library. Visual
collection and validation need Pillow, NumPy, FFmpeg with libx264 and ffprobe.
In a Windows x64 CPython 3.12 virtual environment, install the pinned wheels
for media checks and JSON Schema validation with the following command.

~~~powershell
python -I -B -m pip install --require-hashes -r scripts/evidence/requirements.lock
~~~

Keep the private v0.7.0 checkout, five presets with their original relative
includes, zone data and evidence off Git. Use an idle machine, extracted release
packages outside the player install, a reviewed staged runtime directory and
one frozen cache and title settings seed. The collector creates independent copies.

**Exact telemetry is required.** Historical rounded logs cannot prove zero loss.
The collector rejects these builds. Never enable replay, tracing or capture to
fill gaps in scored evidence. Check collection.json for failures and the separate
recorder and probe exits. Each new run seals a copy of collection.json beside
launch.json. Scored runs record a null probe exit because no probe ran.
Never score a failed collection.

~~~powershell
python -I -B scripts/virage/visual-probe.py verify-suite --suite $suite --virage $virage
python -I -B scripts/evidence/proof.py inventory $stageA --revision $revA --version $verA --build-id $idA --json-out $inventoryA
python -I -B scripts/evidence/proof.py inventory $stageB --revision $revB --version $verB --build-id $idB --json-out $inventoryB
python -I -B scripts/virage/visual-probe.py runtime-hash $runtime
~~~

Pin the reviewed runtime digest and SHA-256 of budgets.v1.json before measuring B.
The checked-in margins are provisional. Calibrate them using independent clean A/A2
recordings before making performance claims. Set the variables to absolute private
paths. Store reports directly in the private parent of the run directories.
Stop on any failed collection. The collector prints the exact child path on success.

~~~powershell
$run = './scripts/virage/run-vodka-virage.ps1'
$common = @{SuiteRoot=$suite; VirageDir=$virage; GameExe=$game; RunsDir=$private;
            CacheDir=$seed; TitleSettingsDir=$settings; DlssDir=$runtime; RuntimeSha256=$runtimePin}
$a = @{Executable=(Join-Path $stageA 'vodka.exe'); Inventory=$inventoryA}
$b = @{Executable=(Join-Path $stageB 'vodka.exe'); Inventory=$inventoryB}
$scored = 'vodka-gate'
$visual = 'vodka-visual-all-zones'
$A1 = & $run @common @a -Role A -Track $scored
$B1 = & $run @common @b -Role B -Track $scored
$VA = & $run @common @a -Role A -Track $visual -CaptureVisuals -CaptureVideo
$VA2 = & $run @common @a -Role A2 -Track $visual -CaptureVisuals -CaptureVideo
$VB = & $run @common @b -Role B -Track $visual -CaptureVisuals -CaptureVideo
$bundle = Join-Path $private "$scored-bundle.json"
$review = Join-Path $private "$scored-review.json"
$result = Join-Path $private "$scored-comparison.json"
python -I -B scripts/virage/review.py collect $A1 $B1 $VA $VA2 $VB --out $bundle
~~~

Repeat the entire five-run set with **both** track variables set to **vodka-rain-gate**.
Release proof requires both comparisons. The shorter visual-gate and fast-drive-visual
presets are for diagnosis. Inspect indoor shadows, downtown day/night, 180 km/h
streaming, abismo-key-road, atlantic-coast, emerald-spring and port-gellhorn-road.
Check the rain trio for overcast skies and visible falling rain in both lighting phases.

Inspect all original triplets, side-by-side images, 16x16 local errors and heatmaps
in the adjacent analysis directory. Play the original MP4s. Capture native PNGs at
8/20/35 seconds and five-second H.264 clips at 10 fps starting at 12/32 seconds.
Fast-drive adds both formats at 65/100/155 seconds. Each frame must land within
100 ms of its scheduled flight QPC. Recapture noisy controls and mismatched scenes.
Record routes and timestamps for missing geometry, flickering clothes or textures,
shimmer, reflections, rain artifacts and LOD or texture pop-in. Separate A/A2 noise,
existing defects and B regressions. Supply one or more --finding arguments.

~~~powershell
python -I -B scripts/virage/review.py decide $bundle --reviewer $name --decision approved --finding $notes --out $review
python -I -B scripts/virage/compare-virage-runs.py $A1 $B1 --review $review --json-out $result
~~~

Use --decision defect for a confirmed regression. The detached digest binds sorted
relative file references, measured subjects, coverage and policy. Run seals bind
package inventories, launch and effective settings snapshots, events, logs and CSVs.
Revalidation decodes the clips again. Hash binding detects changes but cannot
authenticate reviewer identity. Keep old bundles intact when recording a new pair.

| Verdict | Exit | Meaning |
| --- | --- | --- |
| INVALID | 2 | Broken evidence, render loss or incomplete leg. Only completed legs may have diagnostic deltas. |
| REGRESSION | 1 | Per-route budget violation or confirmed visible defect. |
| REVIEW REQUIRED | 3 | Missing, unsigned or outdated approval with intact scoring. |
| PASS | 0 | All route budgets and bound visual approval verified. |

Rows show precedence. Each run reports inclusive 50 and 100 ms hitch rates
per measured minute. Budget checks use `60 * (countB - countA) / routeSeconds`
with the nominal route duration so timing jitter cannot penalize equal counts.
The 8 GB GPU requirement allows DXGI readings of at least 7500 MB.
Tails use nearest rank on raw QPC differences. Low-sample p99.9 is flagged.
Use --root for an explicit private reference root when needed. The optional outcomes
adapter runs after publication. Fixture jobs set VODKA_EVIDENCE_FIXTURE=1.

### Evidence adapter

Use [proof.py](../scripts/evidence/proof.py) with python -I -B and separate argv
elements. All commands accept --json-out or emit UTF-8 JSON on stdout. Check the
current exit code. Inventory accepts a folder or ZIP. The package command verifies
a saved inventory against --root. Validate takes an envelope path, optional --kind
and optional --root (defaults to the envelope parent). Restart takes prime and
restart evidence paths. Reduce takes a JSON array of checks. Report takes a JSON
object containing kind, payload, checks, artifacts and diagnostics. Use fail for a
measured regression and unverified for broken prerequisites. See the
[v1 schema](../scripts/evidence/v1.schema.json).

Store evidence.json beside the original run.json. Retain the merged game output
in victory.log, separate recorder stdout and stderr and any declared port log.
Each exact line includes VODKA_EVIDENCE followed by a space and one JSON object
with event, pid, processStartUtc, utc and qpcNs. Emit effective with settings and
payloadSha256, then startup and render phases in either order, sample records
through the first interval past the measured window, then end. The parser in
[telemetry.py](../scripts/evidence/telemetry.py) names the required counters.
Use raw interval totals, progressing presents, cumulative late work, pool sizes
and descriptor usage and capacity. The [fixture](../scripts/tests/evidence/make_fixture.py)
shows the wire format. Synthetic routes are injected only in tests.

## Collect three private prologue runs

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

For developer builds with the `replay` feature, retain the full log and put every `render interval totals` line covering the selected window in `intervals.log` beside `run.json`. Keep recording through the first interval report after the last selected frame. Use `require_interval_totals` as shown and verify timestamp coverage by eye. The checker reads these raw counts separately because one missing draw in 60 frames rounds to zero in the normal summary. Older builds without these totals are diagnostic only and cannot satisfy the v1 gate. Avoid inferring exact zero loss from rounded samples.

Keep the original timestamps, including their time zones. The capture meter reports once a second. The checker rejects out-of-order intervals, duplicates and gaps of two seconds or more. Such a gap can reflect a real stall or a missing sample. Preserve it for diagnosis. Include an `interval_review` object with `intervals` and `frames` counts from the full selected window to catch truncated evidence at either end.

### Investigating late geometry

Use a fresh private capture directory per run. A replay build records successful graphics pipeline keys in `phase-ready-graphics.txt` when the render phases finish loading. Compare these keys with earlier `capture: requested pipeline still unavailable` entries. The log records up to 128 distinct missing keys per process. A base miss can skip a draw. A quad mask miss can use the base pipeline and change coverage during a fade even if the draw counters stay clean. Flag both for review. Retain the interval counts and inspect the affected scene even when every expected key is present.

To test selective preloading, use `LARP_LAZY_PIPELINES=1` with `LARP_LAZY_DRAWN_REPLAY=1` in the candidate only, keeping lazy mode enabled in the control. This opt-in experiment replays recorded graphics pipelines that have draw or mask history. It requires a populated creation and shader history and respects the preload memory limits. Record the switch separately from graphics settings. Use independent copies of the same starting cache for a performance comparison. Check the selected, unresolved and skipped counts, startup time and memory pressure alongside the first-use results. Keep the feature off by default until matched visual and performance checks pass.

Exit code 2 indicates incomplete input or an error. Exit code 0 means a report was generated. It does not approve the candidate. Check `report.json` for coverage and flags. The side-by-side PNGs show reference, unchanged control and candidate from left to right. The heatmap highlights excess RGB error above the unchanged control. The report includes mean absolute RGB differences, luminance structural similarity, local errors, worst coordinates and optional temporal differences. Keep thresholds fixed across a comparison. They are review aids, especially near moving silhouettes.

Inspect original images, representative matched frames, every flagged region and temporal differences. Check geometry and silhouettes, texture detail, lighting, shadows, reflections, HUD and edge coverage. Verify the unchanged control and test a known visible defect such as an erased patch on a synthetic fixture. Document the evidence paths, findings, exclusions and unresolved differences. A noisy control or mismatched camera requires better capture alignment. Never accept a candidate merely because its errors fit a noisy baseline.

Include driving and city scenes for streaming, a fixed nighttime shoreline and slow pan for water glints, and high-contrast turns for ghosting and Frame Warp edges. Explicitly list untested scenes and hardware. Keep exact byte comparisons for deterministic GPU and CPU replay outputs. Require repeatable performance gains and visual correctness in the affected scenes before enabling any optimization by default.
