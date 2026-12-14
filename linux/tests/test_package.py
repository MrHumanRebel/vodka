"""Offline archive tests. All inputs other than the packager are fixtures."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest


SHADOW = "191ecaed66eea3b1.compute.dxil"
SHADERS = (
    f"shader-replace/{SHADOW}",
    f"shader-replace/nvidia-od/{SHADOW}",
    "shader-replace/0123456789abcdef.pixel.dxil",
    "shader-replace/0123456789abcdef.pixel.views",
    "shader-replace/0123456789abcdef.pixel.interface",
)
FILES = (
    "LICENSE", "CHANGELOG.md", "README.md", "vodka.exe",
    "licenses/D3D12MA-LICENSE.txt", "licenses/D3D12MA-NOTICES.txt",
    "licenses/VI-Ultrawide-CREDITS.txt", "linux/README.md",
    "linux/common.sh", "linux/run.sh", "linux/setup.sh", *SHADERS,
)


class PackageTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="Linux package & test ")
        self.addCleanup(scratch.cleanup)
        self.base = Path(scratch.name)
        self.portable = self.base / "Windows package"
        self.output = self.base / "vodka-linux-x86_64.tar.gz"
        self.command = self.base / "package.py"
        shutil.copyfile(Path(__file__).resolve().parents[1] / "package.py", self.command)
        self.launcher = self.base / "launcher.py"
        self.launcher.write_bytes(b"import sys\r\nprint(sys.argv[1])\r\n")
        for name in FILES:
            file = self.portable / name
            file.parent.mkdir(exist_ok=True, parents=True)
            file.write_bytes(name.encode() + b"\r\n")

    def package(self, *, success=True):
        result = subprocess.run(
            [sys.executable, "-B", self.command, self.portable, self.output],
            capture_output=True, text=True, cwd=self.portable,
        )
        if success:
            self.assertEqual(result.returncode, 0, result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0)
            self.assertNotIn("Traceback", result.stderr)

    def test_payload_and_modes(self):
        for name in (
            "vodka-launcher.exe", "launcher-config.json", "d3dcompiler_47.dll",
            "linux/launcher.py", "linux/build.sh", "licenses/unrelated.txt",
            "shader-replace/nvidia-od/bbbbbbbbbbbbbbbb.compute.dxil",
            "shader-replace/old.pdb", "cache/compiled.dxil", "data/save",
        ):
            file = self.portable / name
            file.parent.mkdir(exist_ok=True)
            file.write_bytes(b"excluded")
        self.package()
        with tarfile.open(self.output) as archive:
            regular = [member.name for member in archive if member.isfile()]
            self.assertCountEqual(
                regular,
                ["vodka/" + name for name in (*FILES, "linux/launcher.py", "vodka-launcher")],
            )
            for item in archive:
                self.assertEqual((item.uid, item.gid, item.mtime), (0, 0, 0))
                if item.isdir():
                    self.assertEqual(item.mode, 0o755)
                    continue
                self.assertTrue(item.isfile())
                name = item.name.removeprefix("vodka/")
                executable = name.endswith((".sh", ".py")) or name == "vodka-launcher"
                self.assertEqual(item.mode, 0o755 if executable else 0o644)
                content = archive.extractfile(item).read()
                if executable:
                    self.assertNotIn(b"\r", content)
                if name == "linux/launcher.py":
                    self.assertEqual(content, self.launcher.read_bytes().replace(b"\r\n", b"\n"))
                elif not executable:
                    self.assertEqual(content, (self.portable / name).read_bytes())

    def test_deterministic(self):
        self.package()
        expected = self.output.read_bytes()
        for name in FILES:
            os.utime(self.portable / name, (1234567890, 1234567890))
        self.output = self.base / "other-name.tar.gz"
        self.package()
        self.assertEqual(self.output.read_bytes(), expected)

    def test_incomplete_input_preserves_previous_release(self):
        self.output.write_bytes(b"previous")
        for path in (self.portable / SHADERS[1], self.portable / "vodka.exe", self.launcher):
            with self.subTest(path=path):
                data = path.read_bytes()
                path.unlink()
                self.package(success=False)
                self.assertEqual(self.output.read_bytes(), b"previous")
                path.write_bytes(data)

    def test_missing_base_shader_is_rejected(self):
        for name in SHADERS:
            if name.endswith(".dxil") and "/nvidia-od/" not in name:
                (self.portable / name).unlink()
        self.package(success=False)
        self.assertFalse(self.output.exists())

    @unittest.skipUnless(sys.platform == "linux", "requires Unix filesystem links")
    def test_rejects_links_in_selected_paths(self):
        for name in ("linux/run.sh", "shader-replace/nvidia-od", "licenses"):
            with self.subTest(name=name):
                src = self.portable / name
                outside = self.base / src.name
                src.rename(outside)
                src.symlink_to(outside, target_is_directory=outside.is_dir())
                self.package(success=False)
                self.assertFalse(self.output.exists())
                src.unlink()
                outside.rename(src)

    @unittest.skipUnless(sys.platform == "linux", "exercises the Linux entry point")
    def test_entry_runs_from_a_different_working_directory(self):
        self.package()
        with tarfile.open(self.output) as archive:
            for name in ("vodka/vodka-launcher", "vodka/linux/launcher.py"):
                item = archive.getmember(name)
                file = self.base / name
                file.parent.mkdir(exist_ok=True, parents=True)
                file.write_bytes(archive.extractfile(item).read())
                file.chmod(item.mode)
        value = "spaces & $variables *"
        result = subprocess.run(
            [self.base / "vodka/vodka-launcher", value],
            capture_output=True, text=True, cwd=self.portable, check=True,
        )
        self.assertEqual(result.stdout, value + "\n")
