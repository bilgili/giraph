#!/usr/bin/env python3
"""Tests of wheel.py (openspec publish-uv-wheels, D10; add-windows-wheel, D1 and D2).
Run: python3 -I ci/scripts/test_wheel.py. The uv case needs `uv` on PATH and skips without it."""
import base64
import hashlib
import io
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import wheel  # noqa: E402

BIN = b"\x7fFAKE-giraph-binary\n" * 50


def floor(name):
    return re.search(rf"^{name}=(\S+)$", (HERE / "floors.sh").read_text(), re.M).group(1).replace(".", "_")


class Base(unittest.TestCase):
    def setUp(self):
        self._t = tempfile.TemporaryDirectory()
        self.tmp = Path(self._t.name)
        self.addCleanup(self._t.cleanup)

    def archive(self, version="1.2.0", triple="aarch64-apple-darwin", skip=(), extra=(), empty=()):
        stem = f"giraph-{version}-{triple}"
        files = {wheel.binary(triple): BIN, "THIRD_PARTY_NOTICES": b"notices\n", "THIRD_PARTY_LICENSES.md": b"licenses\n"}
        for s in skip:
            del files[s]
        for e in empty:
            files[e] = b""
        for e in extra:
            files[e] = b"x"
        path = self.tmp / f"{stem}.tar.gz"
        with tarfile.open(path, "w:gz") as tar:
            d = tarfile.TarInfo(stem)
            d.type, d.mode = tarfile.DIRTYPE, 0o755
            tar.addfile(d)
            for n, data in files.items():
                ti = tarfile.TarInfo(f"{stem}/{n}")
                ti.size, ti.mode = len(data), 0o755 if n.startswith("giraph") else 0o644
                tar.addfile(ti, io.BytesIO(data))
        return path

    def run_cli(self, *args):
        return subprocess.run([sys.executable, "-I", str(HERE / "wheel.py"), *args], capture_output=True, text=True)

    def build(self, archive, out="out"):
        r = self.run_cli("build", str(archive), str(self.tmp / out))
        self.assertEqual(r.returncode, 0, r.stderr)
        return Path(r.stdout.splitlines()[-1])


class Version(unittest.TestCase):
    def test_accepts(self):
        for v, want in [("1.2.3", "1.2.3"), ("0.0.0", "0.0.0"), ("10.20.30", "10.20.30"), ("1.0.0-alpha.1", "1.0.0a1"),
                        ("1.0.0-beta.2", "1.0.0b2"), ("1.0.0-rc.3", "1.0.0rc3"), ("1.0.0-rc.0", "1.0.0rc0")]:
            self.assertEqual(wheel.pep440(v), want)

    def test_rejects(self):
        for v in ["1.1.0-dev.1", "1.0.0-rc1", "1.0.0-rc", "1.0.0+build.5", "1.0.0-rc.1+b", "1.0", "01.0.0", "1.0.0-rc.01",
                  "1.0.0-alpha", "1.0.0-x.1", "v1.0.0", "", "1.0.0-rc.1.2"]:
            with self.assertRaises(SystemExit, msg=v):
                wheel.pep440(v)


class Binary(unittest.TestCase):
    def test_windows_predicate(self):
        self.assertEqual(wheel.binary("x86_64-pc-windows-msvc"), "giraph.exe")
        self.assertEqual(wheel.binary("aarch64-pc-windows-msvc"), "giraph.exe")
        self.assertEqual(wheel.binary("x86_64-unknown-linux-gnu"), "giraph")


class Names(unittest.TestCase):
    def test_names(self):
        self.assertEqual(wheel.wheel_name("1.2.0", "x86_64-unknown-linux-gnu"),
                         f"giraph-1.2.0-py3-none-manylinux_{floor('GLIBC_MAX')}_x86_64.whl")
        self.assertEqual(wheel.wheel_name("1.2.0-rc.1", "aarch64-apple-darwin"),
                         f"giraph-1.2.0rc1-py3-none-macosx_{floor('MACOS_MIN')}_arm64.whl")
        self.assertEqual(wheel.wheel_name("1.2.0", "x86_64-pc-windows-msvc"), "giraph-1.2.0-py3-none-win_amd64.whl")

    def test_triples(self):  # publish.sh builds its target list from this command
        r = subprocess.run([sys.executable, "-I", str(HERE / "wheel.py"), "triples"], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout),
                         (0, "x86_64-unknown-linux-gnu\naarch64-apple-darwin\nx86_64-pc-windows-msvc\n"))

    def test_unknown_triple(self):
        with self.assertRaises(SystemExit):
            wheel.wheel_name("1.2.0", "aarch64-pc-windows-msvc")

    def test_parse(self):  # smoke-wheel.sh reads the version and the triple through this
        self.assertEqual(wheel.parse_archive("d/giraph-1.2.0-rc.1-aarch64-apple-darwin.tar.gz")[1:],
                         ("1.2.0-rc.1", "aarch64-apple-darwin"))
        r = subprocess.run([sys.executable, "-I", str(HERE / "wheel.py"), "parse",
                            "giraph-1.2.0-x86_64-unknown-linux-gnu.tar.gz"], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (0, "1.2.0 x86_64-unknown-linux-gnu\n"))
        with self.assertRaises(SystemExit):
            wheel.parse_archive("giraph-1.2.0-aarch64-pc-windows-msvc.tar.gz")


class Build(Base):
    def test_contents(self):
        a = self.archive()
        w = self.build(a)
        self.assertEqual(w.name, wheel.wheel_name("1.2.0", "aarch64-apple-darwin"))
        z = zipfile.ZipFile(w)
        info = "giraph-1.2.0.dist-info"
        names = [i.filename for i in z.infolist()]
        self.assertEqual(sorted(names), sorted([
            "giraph-1.2.0.data/scripts/giraph", f"{info}/licenses/THIRD_PARTY_NOTICES",
            f"{info}/licenses/THIRD_PARTY_LICENSES.md", f"{info}/METADATA", f"{info}/WHEEL", f"{info}/RECORD"]))
        modes = {i.filename: i.external_attr >> 16 for i in z.infolist()}
        self.assertEqual(modes["giraph-1.2.0.data/scripts/giraph"], 0o100755)
        self.assertTrue(all(m == 0o100644 for n, m in modes.items() if "/scripts/" not in n))
        self.assertTrue(all(i.date_time == (1980, 1, 1, 0, 0, 0) for i in z.infolist()))
        self.assertEqual(z.read("giraph-1.2.0.data/scripts/giraph"), BIN)
        meta = z.read(f"{info}/METADATA").decode()
        for line in ["Metadata-Version: 2.4", "Name: giraph", "Version: 1.2.0", "License-Expression: MIT",
                     "License-File: THIRD_PARTY_NOTICES", "License-File: THIRD_PARTY_LICENSES.md"]:
            self.assertIn(line + "\n", meta)
        self.assertIn(f"Tag: py3-none-macosx_{floor('MACOS_MIN')}_arm64\n", z.read(f"{info}/WHEEL").decode())
        self.assertFalse(any(n.endswith(".py") for n in names))

    def test_windows(self):
        z = zipfile.ZipFile(self.build(self.archive(triple="x86_64-pc-windows-msvc")))
        self.assertEqual(Path(z.filename).name, "giraph-1.2.0-py3-none-win_amd64.whl")
        scripts = [i for i in z.infolist() if "/scripts/" in i.filename]
        self.assertEqual([i.filename for i in scripts], ["giraph-1.2.0.data/scripts/giraph.exe"])
        self.assertEqual(scripts[0].external_attr >> 16, 0o100755)
        self.assertEqual(z.read("giraph-1.2.0.data/scripts/giraph.exe"), BIN)
        self.assertIn("Tag: py3-none-win_amd64\n", z.read("giraph-1.2.0.dist-info/WHEEL").decode())
        self.assertFalse(any(n.endswith(".py") for n in z.namelist()))

    def test_record(self):
        z = zipfile.ZipFile(self.build(self.archive()))
        rec = z.read("giraph-1.2.0.dist-info/RECORD").decode().splitlines()
        self.assertEqual(len(rec), len(z.namelist()))
        for line in rec:
            path, h, size = line.split(",")
            if path.endswith("/RECORD"):
                self.assertEqual((h, size), ("", ""))
                continue
            data = z.read(path)
            want = "sha256=" + base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()
            self.assertEqual((h, int(size)), (want, len(data)))

    def test_reproducible(self):
        a = self.archive()
        self.assertEqual(self.build(a, "o1").read_bytes(), self.build(a, "o2").read_bytes())

    def test_prerelease_and_linux(self):
        w = self.build(self.archive("1.2.0-rc.1", "x86_64-unknown-linux-gnu"))
        self.assertEqual(w.name, f"giraph-1.2.0rc1-py3-none-manylinux_{floor('GLIBC_MAX')}_x86_64.whl")
        self.assertIn("giraph-1.2.0rc1.dist-info/METADATA", zipfile.ZipFile(w).namelist())

    def test_optional_license_file(self):
        z = zipfile.ZipFile(self.build(self.archive(extra=("LICENSE",))))
        self.assertIn("License-File: LICENSE\n", z.read("giraph-1.2.0.dist-info/METADATA").decode())

    def refused(self, archive):
        r = self.run_cli("build", str(archive), str(self.tmp / "bad"))
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(list((self.tmp / "bad").glob("*.whl")) if (self.tmp / "bad").exists() else [], [])

    def test_refuses_extra_entry(self):
        self.refused(self.archive(extra=("extra.txt",)))

    def test_refuses_appledouble(self):
        self.refused(self.archive(extra=("._giraph",)))

    def test_refuses_missing_license(self):
        self.refused(self.archive(skip=("THIRD_PARTY_LICENSES.md",)))

    def test_refuses_empty_license(self):
        self.refused(self.archive(empty=("THIRD_PARTY_NOTICES",)))

    def test_refuses_wrong_name(self):
        self.refused(self.archive(triple="aarch64-pc-windows-msvc"))
        self.refused(self.archive(version="1.1.0-dev.1"))

    def test_refuses_windows_without_exe(self):  # a Windows archive with `giraph`, not `giraph.exe`
        a = self.archive(triple="x86_64-pc-windows-msvc", skip=("giraph.exe",), extra=("giraph",))
        self.refused(a)


@unittest.skipUnless(
    shutil.which("uv") or os.environ.get("CI"), "uv is not on PATH; the scripts job of CI has the pinned uv"
)
class UvPlatform(Base):
    def setUp(self):
        super().setUp()
        if not shutil.which("uv"):  # only reached when CI is set: fail, do not skip
            self.fail("uv is not on PATH in CI")

    """uv installs the Windows wheel as a tool for Windows, and refuses it for Linux (add-windows-wheel, D2)."""

    def install(self, whl, platform):
        d = Path(tempfile.mkdtemp(dir=self.tmp))
        env = {k: v for k, v in os.environ.items() if not k.startswith("UV_")}
        env.update(HOME=str(d / "home"), UV_TOOL_DIR=str(d / "tools"), UV_TOOL_BIN_DIR=str(d / "bin"),
                   UV_CACHE_DIR=str(d / "cache"), UV_NO_CONFIG="1", UV_PYTHON_DOWNLOADS="never")
        r = subprocess.run(["uv", "tool", "install", "--python-platform", platform, "--offline", "--no-index",
                            "--find-links", str(whl.parent), "giraph==1.2.0"], env=env, capture_output=True, text=True)
        return r, sorted(p.name for p in (d / "bin").glob("*"))

    def test_platforms(self):
        whl = self.build(self.archive(triple="x86_64-pc-windows-msvc"))
        # The positive control: the refusal below then means the platform, not a broken setup.
        r, files = self.install(whl, "x86_64-pc-windows-msvc")
        self.assertEqual((r.returncode, files), (0, ["giraph.exe"]), r.stderr)
        r, files = self.install(whl, "x86_64-unknown-linux-gnu")
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(files, [])


if __name__ == "__main__":
    unittest.main()
