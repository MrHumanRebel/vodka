"""Exercise the real Tk event loop under xvfb-run using offline runner fixtures."""
import os
from pathlib import Path
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import launcher


class SettingsTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "vodka" / "launcher.json"
        self.values = launcher.settings(self.path)
        self.values.update(game="/media/My drive/$(example) ; test", runner="Proton")

    def test_atomic_settings(self):
        launcher.save(self.path, self.values)
        self.assertEqual(launcher.settings(self.path), self.values)
        with patch("os.replace", side_effect=OSError), self.assertRaises(OSError):
            launcher.save(self.path, dict(self.values, console="Series X"))
        self.assertEqual(list(self.path.parent.iterdir()), [self.path])
        self.assertEqual(launcher.settings(self.path), self.values)
        if os.name == "posix":
            self.assertEqual(self.path.stat().st_mode & 0o777, 0o600)

    def test_invalid_config_is_preserved(self):
        self.path.parent.mkdir()
        for bad in ["{", "[]", '{"runner":"other"}', '{"game": []}']:
            self.path.write_text(bad)
            with self.assertRaises(ValueError):
                launcher.settings(self.path)
            self.assertEqual(self.path.read_text(), bad)

    def test_launch_and_check_use_literal_arguments(self):
        steps, env = launcher.commands("play", self.values)
        self.assertEqual(steps[0][2:], [self.values["game"], "--", "--console", "series-s"])
        self.assertEqual(env["LARP_FRAME_GENERATION"], "off")
        checks, check_env = launcher.commands("check", self.values)
        self.assertEqual(checks[0][-1], "--check")
        self.assertEqual(checks[1][2:], ["--print-env", *steps[0][2:]])
        self.assertEqual(check_env, env)
        self.values.update(game="--config")
        with self.assertRaises(ValueError):
            launcher.commands("play", self.values)
        self.assertEqual(launcher.commands("compiler", self.values)[0][0][-1], "--install-compiler")

    def test_prefix_is_scoped_to_original_runner(self):
        for current, other in (("wine", "Proton"), ("proton", "Wine")):
            with patch.dict(os.environ, {"VODKA_RUNNER": current, "WINEPREFIX": "/prefix"}):
                self.values["runner"] = current.title()
                self.assertEqual(launcher.commands("check", self.values)[1]["WINEPREFIX"], "/prefix")
                self.values["runner"] = other
                self.assertNotIn("WINEPREFIX", launcher.commands("play", self.values)[1])
                with self.assertRaisesRegex(ValueError, "separate"):
                    launcher.commands("prepare", dict(self.values, **{other.lower() + "_prefix": "/prefix/."}))

    def test_modes_and_environment(self):
        self.values.update(proton="/GE", wine="/opt/wine", proton_prefix="/p1", wine_prefix="/p2",
                           resolution="3440x1440", upscaler_scale="Quality", frame_generation="Inherit")
        with patch.dict(os.environ, {"VKD3D_CONFIG": "custom", "LARP_FRAME_GENERATION": "2x",
                                     "LARP_DISPLAY_MODE": "borderless"}):
            for runner, prefix in (("Proton", "/p1"), ("Wine", "/p2")):
                self.values["runner"] = runner
                for mode in ("Full", "Balanced", "Fast"):
                    self.values["mode"] = mode
                    steps, env = launcher.commands("prepare", self.values)
                    self.assertEqual(steps[0][2:], ["--prepare", mode.lower(), self.values["game"]])
                    self.assertEqual(env, launcher.commands("play", self.values)[1])
                    self.assertEqual(env["WINEPREFIX"], prefix)
                    self.assertEqual(env["LARP_UPSCALER_SCALE"], str(2 / 3))
                    self.assertEqual(env["LARP_RESOLUTION"], "3440x1440")
                    self.assertEqual(env["LARP_FRAME_GENERATION"], "2x")
                    self.assertEqual(env["LARP_DISPLAY_MODE"], "borderless")
                    self.assertEqual(env["VKD3D_CONFIG"], "custom")


class ProgressTests(unittest.TestCase):
    unsupported = "Shader preparation: 2 mesh pipeline checks unsupported on this device."
    none_validated = "prepared     2/2 shaders (1 cached, 1 newly translated, 0 pipelines, 0 skipped)"

    def test_empty_partial_and_fast(self):
        p = launcher.Preparation()
        self.assertIn("No preparation summary", p.result("Full"))
        p.read("PROGRESS 1/4")
        self.assertEqual(p.progress, 25)
        p.read("prepared     0/0 shaders (no shader containers found)")
        self.assertIn("No shaders", p.result("Fast"))
        p = launcher.Preparation()
        p.read("prepared     2/3 shaders (1 cached, 1 newly translated, 1 pipelines, 1 skipped)")
        self.assertIn("skipped", p.result("Full"))
        p = launcher.Preparation()
        p.read("prepared     2/2 shaders (1 cached, 1 newly translated, 0 pipelines, 0 skipped)")
        self.assertIn("Translation complete", p.result("Fast"))
        self.assertIn("No pipelines", p.result("Balanced"))

    def test_fast_reports_partial_translation_without_claiming_all_skips_succeeded(self):
        p = launcher.Preparation()
        p.read("prepared     19043/19048 shaders (19043 cached, 0 newly translated, 0 pipelines, 5 skipped)")
        self.assertEqual(p.result("Fast"), "Translation finished. 5 shaders skipped. Pipelines will compile during play.")
        self.assertIn("skipped", p.result("Balanced"))
        p.read("Shader preparation: 1 shader cache errors.")
        self.assertIn("1 shader cache error", p.result("Fast"))
        p = launcher.Preparation()
        p.read("prepared     0/5 shaders (0 cached, 0 newly translated, 0 pipelines, 5 skipped)")
        self.assertIn("No shaders translated", p.result("Fast"))
        p = launcher.Preparation()
        p.read("prepared     1/2 shaders (0 cached, 1 newly translated, 0 pipelines, 1 skipped)")
        self.assertIn("1 shader skipped", p.result("Fast"))

    def test_validated_replacements_do_not_require_a_raw_cache_entry(self):
        for mode in ("Balanced", "Full"):
            for cached, new in ((0, 19043), (19043, 0)):
                p = launcher.Preparation()
                p.read(f"prepared     19048/19048 shaders ({cached} cached, {new} newly translated, 19048 pipelines, 0 skipped)")
                self.assertEqual(p.result(mode), f"{mode} preparation complete.")

    def test_success_and_failed_pipelines(self):
        p = launcher.Preparation()
        p.read("prepared     2/2 shaders (1 cached, 1 newly translated, 2 pipelines, 0 skipped)")
        self.assertEqual(p.result("Full"), "Full preparation complete.")
        p.read("Shader preparation: 2 pipeline checks failed. These pipelines may need to compile during play.")
        p.read("prepared     8/9 shaders (1 cached, 7 newly translated, 2 pipelines, 1 skipped)")
        self.assertIn("2 pipeline checks failed", p.result("Full"))

    def test_unsupported_mesh_with_and_without_validated_pipelines(self):
        for count, validated in [(0, "No pipelines validated"), (1, "1 pipeline validated"),
                                 (3, "3 pipelines validated")]:
            summary = f"prepared     5/5 shaders (1 cached, 4 newly translated, {count} pipelines, 0 skipped)"
            for lines in [(summary, self.unsupported), (self.unsupported, summary)]:
                with self.subTest(lines=lines):
                    p = launcher.Preparation()
                    for line in lines:
                        p.read(line)
                    for mode in ("Full", "Balanced"):
                        result = p.result(mode)
                        self.assertIn("Translation complete", result)
                        self.assertIn(validated, result)
                        self.assertIn("2 mesh pipeline checks unsupported on this device.", result)
                        self.assertNotIn("failed", result)

    def test_unsupported_mesh_requires_summary_and_pipeline_mode(self):
        p = launcher.Preparation()
        p.read(self.unsupported)
        self.assertIn("No preparation summary", p.result("Full"))
        p.read(self.none_validated)
        self.assertEqual(p.result("Fast"), "Translation complete. Pipelines will compile during play.")

    def test_unsupported_mesh_requires_exact_positive_count_warning(self):
        invalid = [self.unsupported.replace("2", count) for count in
                   ("0", "-1", "+1", "1.5", "?", "18446744073709551616")]
        for line in [*invalid, "log: " + self.unsupported, self.unsupported + " extra", self.unsupported[:-1]]:
            with self.subTest(line=line):
                p = launcher.Preparation()
                p.read(line)
                p.read(self.none_validated)
                self.assertEqual(p.result("Full"), "No pipelines confirmed. Check the log.")

    def test_unsupported_mesh_does_not_mask_other_warnings(self):
        for warning, expected in [
            ("prepared     0/0 shaders (no shader containers found)", "No shaders"),
            ("prepared     1/2 shaders (1 cached, 0 newly translated, 0 pipelines, 1 skipped)", "skipped"),
            ("Shader preparation: 3 pipeline checks failed.", "3 pipeline checks failed"),
            ("Shader preparation: 4 shader cache errors.", "4 shader cache errors"),
        ]:
            for lines in [(warning, self.unsupported), (self.unsupported, warning)]:
                with self.subTest(lines=lines):
                    p = launcher.Preparation()
                    if not warning.startswith("prepared"):
                        p.read(self.none_validated)
                    for line in lines:
                        p.read(line)
                    self.assertIn(expected, p.result("Full"))


@unittest.skipUnless(sys.platform == "linux" and os.environ.get("DISPLAY"), "requires Linux with X or Xvfb")
class DesktopTests(unittest.TestCase):
    def test_desktop_actions(self):
        import tkinter as tk
        root = tk.Tk()
        self.addCleanup(root.destroy)
        with tempfile.TemporaryDirectory() as tmp, patch.object(launcher, "HERE", Path(tmp)):
            path = Path(tmp)
            (path / "setup.sh").write_text('test "$1" = --check && echo "Setup passed"\n')
            (path / "run.sh").write_text("""
case "$1" in
  --print-env) echo "Checked path $2" ;;
  --prepare)
    echo "PROGRESS 2/2"
    echo "Shader preparation: 1 pipeline checks failed." >&2
    echo "prepared     2/2 shaders (1 cached, 1 newly translated, 2 pipelines, 0 skipped)" ;;
  *) echo "game failed" >&2; exit 23 ;;
esac
""")
            app = launcher.Launcher(root, path / "settings.json")
            app.values["game"].set("/tmp/example game")
            app.values["mode"].set("Balanced")
            self.assertIn("previously used", app.hint.get())

            def run(action):
                app.start(action)
                self.assertTrue(app.busy)
                app.start("play")  # A second action must not start while the first runs.
                self.assertEqual(app.action, action)
                app.close()
                self.assertTrue(root.winfo_exists())
                deadline = time.monotonic() + 5
                while app.busy and time.monotonic() < deadline:
                    root.update()
                    time.sleep(0.005)
                self.assertFalse(app.busy)
                self.assertFalse(any(field.instate(["disabled"]) for field in app.fields))
                return app.log.get("1.0", "end")

            self.assertIn("Setup passed\nChecked path /tmp/example game", run("check"))
            self.assertIn("PROGRESS 2/2", run("prepare"))
            self.assertIn("1 pipeline checks failed", app.status.get())
            self.assertIn("game failed", run("play"))
            self.assertIn("exit 23", app.status.get())
            self.assertEqual(app.tabs.select(), str(app.logtab))
            logfile = path / "recent.log"
            with patch("tkinter.filedialog.asksaveasfilename", return_value=str(logfile)):
                app.save_log()
            self.assertIn("game failed", logfile.read_text())
            self.assertEqual(launcher.settings(app.path)["mode"], "Balanced")
            app.append(["test"] * 2000)
            self.assertLessEqual(int(app.log.index("end").split(".")[0]), 1501)


if __name__ == "__main__":
    unittest.main()
