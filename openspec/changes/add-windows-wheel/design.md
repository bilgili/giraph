## Context

The change `publish-uv-wheels` builds one wheel for each Linux and macOS archive (`wheel.py`), installs it with a pinned uv in the build job (`smoke-wheel.sh`), and uploads the wheels in `publish.sh` before the release. The change `add-windows-target` added a third archive, `giraph-<version>-x86_64-pc-windows-msvc.tar.gz` with `giraph.exe`, and made no Windows wheel. `wheel.py` refuses the Windows triple, and `publish.sh` expects two wheels.

The Windows job runs on the Linux runner in the `messense/cargo-xwin` image, which has Wine. uv cannot run a Windows tool install on this runner: `uv tool install` needs a Windows Python interpreter.

A spike with uv 0.11.26 (the CI pin) shows that `uv pip install --target <dir> --python-platform x86_64-pc-windows-msvc --offline --no-index --find-links <dir> giraph==<version>` installs a `win_amd64` wheel on Linux or macOS and puts `giraph.exe` in `<dir>/bin/`. The same command with `--python-platform x86_64-unknown-linux-gnu` refuses the wheel.

## Goals / Non-Goals

**Goals:**
- One Windows wheel with the same `giraph.exe` bytes as the Windows archive.
- A smoke test that proves that uv accepts the wheel for Windows and installs the right file.
- `uv tool install giraph --default-index giraph=<registry URL>` installs giraph on Windows.

**Non-Goals:**
- An `aarch64` Windows wheel.
- A uv tool install under Wine.
- Public PyPI.

## Decisions

### D1. One owner: `wheel.py`

`wheel.py` stays the only owner of the triples, the platform tags, and the PEP 440 map. `TRIPLES` adds `x86_64-pc-windows-msvc`. `platform_tag` maps it to `win_amd64`. The binary name of a triple is `giraph.exe` for the Windows triple and `giraph` for the others. `read_archive` reads that name, and `build` writes it to `giraph-<version>.data/scripts/<name>`. Installers copy that directory to the script directory: `Scripts\` on Windows. `publish.sh` and `smoke-wheel.sh` take the triples and the names from `wheel.py` only, so no script keeps its own list.

Discarded alternative: a Python launcher script in the wheel. It adds code, and it needs a Python interpreter at run time.

### D2. The Windows wheel smoke test

`smoke-wheel.sh` keeps its interface, `<wheel> <archive>`. For the Windows triple, it runs these steps:

1. `uv pip install --target <empty dir> --python-platform x86_64-pc-windows-msvc --offline --no-index --find-links <dir with this wheel only> giraph==<pep440 version>`, with the same empty uv directories and environment as the Linux and macOS case.
2. Check that `<dir>/bin/giraph.exe` exists and has the same bytes as `giraph.exe` of the archive.
3. Run `<dir>/bin/giraph.exe --version` under Wine, and compare the output with `giraph <version>`.

The `--python-platform` resolution is the check that the platform tag is right for Windows: uv refuses a wheel whose tag does not match. The interpreter for the resolution is the `python3` of the image; the wheel tag `py3-none` matches any Python 3.

Discarded alternatives:
- A uv tool install under Wine: it needs a Windows Python and a Windows uv, and Wine support for both is not proven.
- A check of the zip entries only: it does not prove that an installer accepts the wheel for Windows.

### D3. CI

The Windows build job adds the `.uv-linux` template (the pinned Linux uv), runs `wheel.py build` on its archive, and runs `smoke-wheel.sh`. The `.windows` template installs `python3` with apt. The job keeps its `.package` artifacts, which already include `dist-out/*.whl`.

### D4. Publication

`publish.sh` builds the wheel list from the three triples of `wheel.py`, so the release check expects three archives, their checksum files, `SHA256SUMS`, and three wheels. The upload order, the read-before-write check of the index, the skip of a wheel with the same digest, and every guard of `publish-uv-wheels` do not change.

The TLA+ (Temporal Logic of Actions) model of `publish-uv-wheels` treats the wheels of a run as one set and checks every property for the whole set. A third member changes no state transition, so this change has no new model. The design review re-runs the model with three wheels to confirm this.

## Risks / Trade-offs

- [Cross-platform install is not a Windows install] → `uv pip install --target` checks the tag and the file layout, but not the uv tool shims on Windows. The owner runs `uv tool install` on a Windows machine before the first release with the Windows wheel (task 4.3).
- [Wine is not Windows] → The `--version` run under Wine proves that the binary starts, as in the archive smoke test of `add-windows-target`.
