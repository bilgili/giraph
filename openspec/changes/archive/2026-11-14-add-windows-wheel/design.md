## Context

The change `publish-uv-wheels` builds one wheel for each Linux and macOS archive (`wheel.py`), installs it with a pinned uv in the build job (`smoke-wheel.sh`), and uploads the wheels in `publish.sh` before the release. The change `add-windows-target` added a third archive, `giraph-<version>-x86_64-pc-windows-msvc.tar.gz` with `giraph.exe`, and made no Windows wheel. `wheel.py` refuses the Windows triple, and `publish.sh` expects two wheels.

The Windows job runs on the Linux runner in the `messense/cargo-xwin` image, which has Wine. The image has `python3` through the dependencies of `libglib2.0-dev`. uv needs an interpreter for `--python-platform`, and the wheel tag `py3-none` matches any Python 3.

A spike with uv 0.11.26 (the CI pin) shows these facts:
- `uv tool install --python-platform x86_64-pc-windows-msvc --offline --no-index --find-links <dir> giraph==<version>` installs a `win_amd64` wheel on Linux or macOS. uv prints `Installed 1 executable: giraph.exe`.
- The tool bin directory then holds `giraph.exe`, a link to the tool environment, with the bytes of the archive exe. The receipt holds the entry point `giraph.exe`.
- uv refuses the tags `win32`, `win_arm64`, and `manylinux_2_39_x86_64` for `x86_64-pc-windows-msvc`. uv accepts `py3-none-any`.
- uv refuses the `win_amd64` wheel for `--python-platform x86_64-unknown-linux-gnu`.

## Goals / Non-Goals

**Goals:**
- One Windows wheel with the same `giraph.exe` bytes as the Windows archive.
- A smoke test that proves that the uv tool code accepts the wheel for Windows and installs the right file.
- `uv tool install giraph --default-index giraph=<registry URL>` installs giraph on Windows.

**Non-Goals:**
- An `aarch64` Windows wheel.
- A uv tool install under Wine.
- Public PyPI.

## Decisions

### D1. One owner: `wheel.py`

`wheel.py` stays the only owner of the wheel targets, their platform tags, the binary path in the wheel, and the PEP 440 (Python Enhancement Proposal 440) map. `TRIPLES` adds `x86_64-pc-windows-msvc`. `platform_tag` maps it to `win_amd64`. The binary name of a triple is `giraph.exe` for the Windows triple and `giraph` for the other triples. `read_archive` reads that name, and `build` writes it to `giraph-<version>.data/scripts/<name>`. Installers copy that directory to the script directory: `Scripts\` on Windows.

The new command `wheel.py triples` prints the wheel targets, one for each line, in the order of `TRIPLES`. `publish.sh` builds its wheel list from this command and loops over the indexes of that list. No loop and no message of `publish.sh` holds the count of the wheels.

`publish.sh` also builds its archive list from `wheel.py triples`. Today every archive target has a wheel: the requirement "Release targets" names three targets, and "Python wheels" names the same three. One list in `publish.sh` thus replaces two lists that must agree. The coupling is explicit: a later target with an archive and no wheel needs a second list in `publish.sh` again. That change is local to `publish.sh`, and `test-publish.sh` shows it.

These lists stay:
- The loop of `smoke.sh`. It is the archive smoke test, and it runs before `wheel.py`.
- The binary name in `smoke.sh` and `smoke-wheel.sh`: one `case` line on `*-windows-*`. The name is a fact of the package. A `wheel.py` command for one string adds an interface with no gain.
- The fake distribution of `test-publish.sh`. It takes the wheel names from `wheel.py`.

Discarded alternative: a Python launcher script in the wheel. It adds code, and it needs a Python interpreter at run time.

### D2. The Windows wheel smoke test

`smoke-wheel.sh` keeps its interface, `<wheel> <archive>`, and keeps one install command for every triple:

`uv tool install [--python-platform x86_64-pc-windows-msvc] --offline --no-index --find-links <dir with this wheel only> giraph==<pep440 version>`

The install uses the same empty uv directories and the same environment for every triple. The script has one branch on `*-windows-*`. For each triple, only three items differ: the binary name, the platform flag, and the run of the binary.

For every triple, the script checks these points:
1. The tool bin directory holds the binary.
2. The real file of that entry has the same bytes as the binary of the archive.

For Linux and macOS, the script also checks that the real file is executable, and that the installed `giraph --version` prints `giraph <version>`. For Windows, the script checks that the uv receipt holds the entry point `giraph.exe`. The script does not run the installed `giraph.exe` under Wine. `smoke.sh` ran the same bytes under Wine in the same job, and the byte comparison proves that no install step changed them. Wine ignores the file mode and the path, so a second Wine run adds no check.

The `--python-platform` resolution is the check of the platform tag: uv refuses a wheel whose tag the platform does not support. The cross-platform tool install runs the uv tool code: the discovery of executables from `RECORD`, the tool bin directory, and the receipt. That code decides if `giraph.exe` reaches `PATH` on Windows.

`test_wheel.py` holds the negative case: uv refuses the Windows wheel for `--python-platform x86_64-unknown-linux-gnu` and installs no file. The test uses `uv` from `PATH`, and it skips with a reason when `uv` is absent. The `scripts` job gets the pinned uv, so the case runs in the gate.

Trade-off: a later uv can refuse a cross-platform tool install. The uv pin makes that change visible at the next update of the pin.

Discarded alternatives:
- `uv pip install --target <dir> --python-platform x86_64-pc-windows-msvc`. It checks the tag and the file layout, but it does not run the tool code. It also gives `smoke-wheel.sh` a second install mode.
- A uv tool install under Wine. It needs a Windows Python and a Windows uv, and Wine support for both is not proven.
- A check of the zip entries only. It does not prove that an installer accepts the wheel for Windows.

### D3. CI

The job `build-windows` composes its `before_script` as `build-linux` does: `!reference [.windows, before_script]`, then `!reference [.uv-linux, before_script]`. It does not use `extends` for `.uv-linux`, because GitLab replaces the array `before_script` on `extends`, and the `rustup` steps of `.windows` then do not run. The job runs `wheel.py build` on its archive, then `smoke-wheel.sh`. The job keeps its `.package` artifacts, which already include `dist-out/*.whl`.

The apt line of `.windows` installs `python3`. This makes the dependency explicit: `wheel.py` and the uv of `smoke-wheel.sh` need it, and the image no longer has to supply it.

The `scripts` job also composes `!reference [.uv-linux, before_script]`, so the negative uv case of `test_wheel.py` runs (D2).

### D4. Publication

`publish.sh` builds the wheel list and the archive list from `wheel.py triples` (D1). The release check thus expects three archives, their checksum files, and three wheels, and `publish.sh` builds `SHA256SUMS` over the three archives. The upload order, the read-before-write check of the index, the skip of a wheel with the same digest, and every guard of `publish-uv-wheels` do not change.

The TLA+ (Temporal Logic of Actions) model `design.tla` of this change is the archived model of `publish-uv-wheels` with the target count as the constant `NTargets`. Each target has one archive (step 4) and one wheel (step 4b). With `NTargets = 2` the model gives 25,949 distinct states, the same count as the archived model. Thus the parametrization does not change the archived model.

The model check with `NTargets = 3` gives these results. All runs use `-workers 1`, two commits, three runs, two attempts, and five actions of a person, unless the row says otherwise.

| Configuration | Change | Result | Distinct states |
|---|---|---|---|
| `design-n2.cfg` | `NTargets = 2`, the archived design (regression). | No error. | 25,949 |
| `design.cfg` | The design of this change. | No error. | 38,329 |
| `design-delany.cfg` | A delete of the version at any idle time. | No error. | 38,843 |
| `design-nomanual.cfg` | No wheel check at step 3, no manual create. | No error. | 33,225 |
| `design-rogue-pypi.cfg` | A rogue wheel with the name of the run. | No error. | 63,148 |
| `design-wide-nomanual.cfg` | Three attempts, six actions, no manual create. | No error. | 169,247 |
| `design-asis.cfg` | Mutant: no wheel check at step 3. | `OkMeansWheels` fails. | 4,533 |
| `design-asis-delany.cfg` | Mutant: as above, with a delete while a release exists. | `OkMeansWheels` fails. | 13,217 |
| `design-nodigest.cfg` | Mutant: no digest comparison. | `WheelsOfRelease` fails. | 31,959 |
| `design-noskip.cfg` | Mutant: no skip of a stored wheel. | `NoSelfBlock` fails. | 13,066 |
| `design-norecheck.cfg` | Mutant: no step 5. | `RetagOnlyInLastGap` fails. | 4,703 |
| `design-naive.cfg` | Mutant: no step 7. | `ReleaseConsistent` fails. | 6,825 |
| `design-rogue.cfg` | A rogue writer of the generic files (accepted risk). | `BadIsFlagged` fails. | 5,270 |
| `design-rogue-foreign.cfg` | A rogue wheel of another name (accepted risk). | `NoForeignWheel` fails. | 3,012 |
| `witness-partial.cfg` | Witness: a failed job leaves one wheel of three. | `NoPartialFail` fails. | 450 |
| `witness-skip.cfg` | Witness: a retry skips its stored wheel and ends green. | `NoSkipOk` fails. | 27,798 |
| `design-wide.cfg` | Three attempts, six actions, manual create. | `BadIsFlagged` fails (see Risks). | 41,736 |
| `design-wide-n2.cfg` | The same bounds with `NTargets = 2`. | `BadIsFlagged` fails (see Risks). | 34,718 |

Every invariant holds with three wheels, and every mutant still fails. A partial upload of one wheel of three and the skip on a re-run are reachable and safe. A third wheel adds no new state transition, so the protocol needs no new guard. `design.tlc.log` holds the output of every run. `review.md` has the commands and the witness traces.

`test-publish.sh` asserts that `wheel.py triples` gives three targets, and it fails with a clear message otherwise. The fault positions stay fixed for three wheels. The last wheel upload is the request `10 + nw`. The second read of the tag (step 5) is the request `12 + nw`. The last wheel is the wheel upload `nw`. Thus each case still tests the step that its name gives.

## Risks / Trade-offs

- [Cross-platform install is not a Windows install] → The cross-platform `uv tool install` runs the uv tool code, but not the Windows scheme (`Scripts\`) and not the copy of `giraph.exe` to the bin directory. Task 4.3 covers both, in two stages. Before the merge, the owner installs the wheel of a dry-run pipeline on Windows. After the first release with the wheel, the owner installs from the registry and runs `uv tool upgrade`.
- [A later uv refuses a cross-platform tool install] → The uv pin makes the change visible at the next update of the pin (D2).
- [Windows locks a running exe] → On Windows, uv copies `giraph.exe` into the bin directory. `uv tool upgrade giraph` fails while `giraph watch` or the query server runs. The install documentation tells the person to stop both first.
- [Manual create during a stale publish job] → With six actions of a person, `BadIsFlagged` fails for two targets and for three targets with the same trace. A job uploads the files and fails at step 4b. A person moves the tag to a second commit, and a second job starts. The person moves the tag back and creates the release by hand. The second job still holds the resource group, overwrites a generic file, and fails at step 5. No job flags the release. The trace exists before this change, with two targets. The trust boundary D9 of `publish-gitlab-release` covers it, and it is out of scope. A follow-up can tell the person to create a release by hand only when no publish job runs.
