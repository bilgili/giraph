## 1. Design

- [x] 1.1 Re-run the TLA+ model of `publish-uv-wheels` with three wheels, or record why no run is needed (design D4).
- [x] 1.2 Fold the review findings into `design.md`.

## 2. Wheel

- [x] 2.1 `wheel.py`: the Windows triple, `win_amd64`, `giraph.exe`, and the command `triples` (design D1). Update `test_wheel.py`: use `aarch64-pc-windows-msvc` as the unknown triple, check the mode of `giraph.exe`, and add the negative uv case (design D2). Remove the comment "no wheel, so no triple here".
- [x] 2.2 `smoke-wheel.sh`: the Windows branch with `uv tool install --python-platform x86_64-pc-windows-msvc`, the byte comparison, and the receipt check (design D2).

## 3. Pipeline and docs

- [x] 3.1 `publish.sh` takes the targets from `wheel.py triples` and loops over the indexes of its wheel list. Change "both wheels" to "all wheels" (design D1, D4). `test-publish.sh` expects three wheels, asserts three targets and keeps fixed fault positions, and replaces the stray Windows wheel case with "Missing Windows wheel" and "Windows wheel missing from the registry".
- [x] 3.2 `.gitlab-ci.yml`: the wheel steps in `build-windows`, with `!reference [.uv-linux, before_script]`; the pinned uv in `scripts`; the comment that the image has `python3`; the header comment (design D3).
- [x] 3.3 `README.md`, `docs/release.md`, `CHANGELOG.md`: the uv install on Windows, the PowerShell form of the credentials, `uv tool update-shell`, the first version with a Windows wheel, the ARM64 note, and the lock of a running exe. Remove the text "no Windows wheel" and "two wheels".

## 4. Verification

- [x] 4.1 `shellcheck`, `check-pins.sh`, `test-publish.sh`, `test_wheel.py`, and `openspec validate add-windows-wheel --strict` pass. A local run of `smoke-wheel.sh` on a fake Windows archive passes, and a wheel with the tag `win32` fails it.
- [x] 4.2 A dry-run pipeline passes on GitLab.
- [x] 4.3 The owner checks the Windows install in two stages:
  - [x] 4.3a Before the merge, download the Windows wheel from the job `build-windows` of a dry-run pipeline. In PowerShell, run `uv tool install --offline --no-index --find-links <dir> giraph==<pep440>`, then `giraph --version`, then `giraph install` in a test repository.
  - [x] 4.3b (moved to step 11 of "Cut a release" in `docs/release.md`, because it needs a release that carries the wheel) After the first release with the Windows wheel, or after an rc tag, run `uv tool install giraph --default-index giraph=<registry URL>` from the registry (with `giraph==<rc>` for an rc tag). Then run `uv tool upgrade giraph`.

## 5. Archive

- [x] 5.1 At archive time, change the Purpose of `openspec/specs/release-packaging/spec.md`. Remove "The Windows target has no wheel", and name one wheel for each of the three targets.
