#!/usr/bin/env python3
"""Python wheels of the release packages (openspec publish-uv-wheels, D2 to D5; add-windows-wheel, D1).

Usage:
  wheel.py triples                   print the wheel targets, one for each line
  wheel.py pep440 <version>          print the PEP 440 form of a giraph version
  wheel.py name <version> <triple>   print the wheel file name for a version and a release triple
  wheel.py parse <archive>           print the version and the triple of a release archive name
  wheel.py build <archive> <out-dir> write the wheel of a release archive; the last stdout line is its path

The wheel holds the binary of the archive byte for byte, so the smoke test of the archive covers it.
The platform tag comes from floors.sh, the version from the archive name. Neither is an argument of
`build`, so a wrong argument cannot mislabel a wheel. Stdlib only.
"""
import base64
import hashlib
import io
import re
import sys
import tarfile
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
# The wheel targets. publish.sh takes its target list from `wheel.py triples` (add-windows-wheel, D1).
TRIPLES = ("x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc")
SUMMARY = "Incremental, git-versioned code graph with git hooks and an MCP query server"
# Fixed zip entry time (the zip format cannot go below 1980), so a rebuild gives the same bytes.
EPOCH = (1980, 1, 1, 0, 0, 0)
LICENSES = ("THIRD_PARTY_NOTICES", "THIRD_PARTY_LICENSES.md", "LICENSE")


def fail(msg):
    sys.exit(f"wheel.py: {msg}")


def pep440(version):
    """1.2.3 -> 1.2.3; 1.2.3-alpha.4 / -beta.4 / -rc.4 -> 1.2.3a4 / b4 / rc4. Anything else fails (D3)."""
    m = re.fullmatch(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-(alpha|beta|rc)\.(0|[1-9]\d*))?", version)
    if not m:
        fail(f"version '{version}' has no PEP 440 form; use X.Y.Z or X.Y.Z-alpha.N, -beta.N, -rc.N")
    base = ".".join(m.group(1, 2, 3))
    pre = {"alpha": "a", "beta": "b", "rc": "rc"}.get(m[4], "")
    return base + (pre + m[5] if pre else "")


def floors():
    """MACOS_MIN and GLIBC_MAX of floors.sh, the one file that holds the platform floors."""
    text = (HERE / "floors.sh").read_text()
    got = dict(re.findall(r"^(MACOS_MIN|GLIBC_MAX)=([0-9]+\.[0-9]+)$", text, re.M))
    if set(got) != {"MACOS_MIN", "GLIBC_MAX"}:
        fail("floors.sh must set MACOS_MIN and GLIBC_MAX to <major>.<minor>")
    return got


def platform_tag(triple):
    f = floors()
    if triple == "aarch64-apple-darwin":
        return "macosx_{}_arm64".format(f["MACOS_MIN"].replace(".", "_"))
    if triple == "x86_64-unknown-linux-gnu":
        return "manylinux_{}_x86_64".format(f["GLIBC_MAX"].replace(".", "_"))
    if triple == "x86_64-pc-windows-msvc":
        return "win_amd64"
    fail(f"unsupported triple '{triple}'; wheels exist for {', '.join(TRIPLES)}")


def wheel_name(version, triple):
    return f"giraph-{pep440(version)}-py3-none-{platform_tag(triple)}.whl"


def parse_archive(path):
    stem = Path(path).name
    if not stem.endswith(".tar.gz"):
        fail(f"'{stem}' is not a .tar.gz archive")
    stem = stem[: -len(".tar.gz")]
    for t in TRIPLES:
        if stem.startswith("giraph-") and stem.endswith("-" + t):
            return stem, stem[len("giraph-") : -len(t) - 1], t
    fail(f"archive name '{stem}' is not giraph-<version>-<triple> for a release triple")


def binary(triple):
    """The executable of the package, at .data/scripts/<binary> in the wheel."""
    return "giraph.exe" if triple == "x86_64-pc-windows-msvc" else "giraph"


def read_archive(path, stem, exe):
    """The files of the package directory, by name. Refuses any other entry."""
    files = {}
    with tarfile.open(path, "r:gz") as tar:
        for m in tar.getmembers():
            if m.name in (stem, stem + "/") and m.isdir():
                continue
            name = m.name[len(stem) + 1 :] if m.name.startswith(stem + "/") else None
            if not m.isfile() or name not in (exe,) + LICENSES:
                fail(f"unexpected archive entry '{m.name}'")
            files[name] = tar.extractfile(m).read()
    for need in (exe, "THIRD_PARTY_NOTICES", "THIRD_PARTY_LICENSES.md"):
        if not files.get(need):
            fail(f"{stem}/{need} is missing or empty")
    return files


def record_hash(data):
    return "sha256=" + base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()


def build(archive, out_dir):
    stem, version, triple = parse_archive(archive)
    exe = binary(triple)
    files = read_archive(archive, stem, exe)
    pv, tag = pep440(version), platform_tag(triple)
    info = f"giraph-{pv}.dist-info"
    licenses = [n for n in LICENSES if n in files]
    metadata = "".join(
        [
            "Metadata-Version: 2.4\n",
            "Name: giraph\n",
            f"Version: {pv}\n",
            f"Summary: {SUMMARY}\n",
            "License-Expression: MIT\n",
        ]
        + [f"License-File: {n}\n" for n in licenses]
    )
    wheel = f"Wheel-Version: 1.0\nGenerator: giraph ci/scripts/wheel.py\nRoot-Is-Purelib: false\nTag: py3-none-{tag}\n"
    # (path in the wheel, bytes, unix mode). Installers copy .data/scripts to the bin directory.
    entries = [(f"giraph-{pv}.data/scripts/{exe}", files[exe], 0o755)]
    entries += [(f"{info}/licenses/{n}", files[n], 0o644) for n in licenses]
    entries += [(f"{info}/METADATA", metadata.encode(), 0o644), (f"{info}/WHEEL", wheel.encode(), 0o644)]
    record = "".join(f"{p},{record_hash(d)},{len(d)}\n" for p, d, _ in entries) + f"{info}/RECORD,,\n"
    entries.append((f"{info}/RECORD", record.encode(), 0o644))

    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    dest = out / wheel_name(version, triple)
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for p, d, mode in entries:
            zi = zipfile.ZipInfo(p, EPOCH)
            zi.external_attr = (0o100000 | mode) << 16
            zi.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(zi, d)
    dest.write_bytes(buf.getvalue())
    print(dest)


def main(argv):
    if argv == ["triples"]:
        print("\n".join(TRIPLES))
    elif len(argv) == 2 and argv[0] == "pep440":
        print(pep440(argv[1]))
    elif len(argv) == 2 and argv[0] == "parse":
        _, version, triple = parse_archive(argv[1])
        print(version, triple)
    elif len(argv) == 3 and argv[0] == "name":
        print(wheel_name(argv[1], argv[2]))
    elif len(argv) == 3 and argv[0] == "build":
        build(argv[1], argv[2])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
