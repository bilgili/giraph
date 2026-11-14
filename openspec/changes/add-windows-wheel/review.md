# Design review: add-windows-wheel

Reviewer: an independent design-review agent, 2026-11-15. The review reads `proposal.md`, `design.md`, `tasks.md`, the delta `specs/release-packaging/spec.md`, the base spec, and the code that the change touches. The review changes no code and no design file.

The review adds these files beside the proposal:

- `design.tla`: a copy of the archived model of `publish-uv-wheels` with the target count as the constant `NTargets`.
- The `.cfg` files: the archived configurations with `NTargets = 3`, a regression with `NTargets = 2`, two witnesses, and three configurations with wider bounds.
- `design.tlc.log`: the output of `sany` and of every TLC (TLA+ model checker) run.

Memory: the claude-mem tools of mcpflow were not available in this session (no `claudemem_*` tool loaded). No memory lookup was done.

## Verdict

The protocol of `publish.sh` stays correct with three wheels. The model check confirms D4. The wheel layout, the tag `win_amd64`, and `RECORD` are correct. Four MAJOR findings need a change before implementation: the smoke test uses a weaker install command than necessary (F1), the seam of D1 does not exist in `wheel.py` (F2), `test-publish.sh` encodes request numbers (F3), and task 4.3 cannot run in the order that it states (F4). No finding is BLOCK.

## TLA+ results

`design.tla` replaces the fixed targets `{"lin", "mac"}` and the fixed steps `up1`, `up2`, `wh1`, `wh2` with `Targets == 1..NTargets` and generated step names. Each target has one archive (step 4) and one wheel (step 4b). The constant `Probe` only marks the skip of step 4b for one witness. With `Probe = FALSE` the field stays `FALSE` and adds no state.

The regression `design-n2.cfg` gives 25,949 distinct states. The archived table also gives 25,949. Thus the parametrization does not change the archived model.

All runs use `-workers 1`. Bounds: two commits, three runs, two attempts, five actions of a person, unless the row says otherwise.

| Configuration | NTargets | Change | Expected | Result | Distinct states |
|---|---|---|---|---|---|
| `design-n2.cfg` | 2 | The archived design (regression). | No error. | No error. | 25,949 |
| `design.cfg` | 3 | The design of D7. | No error. | No error. | 38,329 |
| `design-delany.cfg` | 3 | A delete of the version at any idle time. | No error. | No error. | 38,843 |
| `design-nomanual.cfg` | 3 | No wheel check at step 3, no manual create. | No error. | No error. | 33,225 |
| `design-rogue-pypi.cfg` | 3 | A rogue wheel with the name of the run. | No error. | No error. | 63,148 |
| `design-wide-nomanual.cfg` | 3 | Three attempts, six actions, no manual create. | No error. | No error. | 169,247 |
| `design-asis.cfg` | 3 | Mutant: no wheel check at step 3. | `OkMeansWheels` fails. | `OkMeansWheels` fails. | 4,533 |
| `design-asis-delany.cfg` | 3 | Mutant: as above, delete while a release exists. | `OkMeansWheels` fails. | `OkMeansWheels` fails. | 13,217 |
| `design-nodigest.cfg` | 3 | Mutant: no digest comparison. | `WheelsOfRelease` fails. | `WheelsOfRelease` fails. | 31,959 |
| `design-noskip.cfg` | 3 | Mutant: no skip of a stored wheel. | `NoSelfBlock` fails. | `NoSelfBlock` fails. | 13,066 |
| `design-norecheck.cfg` | 3 | Mutant: no step 5. | `RetagOnlyInLastGap` fails. | `RetagOnlyInLastGap` fails. | 4,703 |
| `design-naive.cfg` | 3 | Mutant: no step 7. | `ReleaseConsistent` fails. | `ReleaseConsistent` fails. | 6,825 |
| `design-rogue.cfg` | 3 | A rogue writer of the generic files (accepted risk). | `BadIsFlagged` fails. | `BadIsFlagged` fails. | 5,270 |
| `design-rogue-foreign.cfg` | 3 | A rogue wheel of another name (accepted risk). | `NoForeignWheel` fails. | `NoForeignWheel` fails. | 3,012 |
| `witness-partial.cfg` | 3 | Witness: a failed job leaves one wheel of three. | `NoPartialFail` fails. | `NoPartialFail` fails. | 450 |
| `witness-skip.cfg` | 3 | Witness: a retry skips its stored wheel and ends green. | `NoSkipOk` fails. | `NoSkipOk` fails. | 27,798 |
| `design-wide.cfg` | 3 | Three attempts, six actions, manual create. | See F8. | `BadIsFlagged` fails. | 41,736 |
| `design-wide-n2.cfg` | 2 | The same bounds with two targets. | See F8. | `BadIsFlagged` fails. | 34,718 |

The witness traces:

- `witness-partial.cfg`: the job uploads the seven files. The registry stores the Linux wheel, and the answer is lost. The job fails with one wheel of three in the registry.
- `witness-skip.cfg`: the same first attempt, then a retry of the publish job. The retry skips the stored Linux wheel, uploads the macOS wheel and the Windows wheel, passes step 5, and creates the release.
- `design-noskip.cfg`: the same first attempt. Without the skip, the retry gets 400 for its own stored wheel.

Every invariant holds with three wheels. Every mutant still fails. A partial upload of one wheel of three and the skip on a re-run are reachable and safe. A third wheel adds no new state transition. D4 is correct in its result. F7 corrects its reason.

Commands:

```sh
cd openspec/changes/add-windows-wheel
sany design.tla
tlc design.tla -config design.cfg -workers 1
```

Use the same `tlc` command with each other `.cfg` file of the table.

## Checks of the design claims

| Claim | Result | Evidence |
|---|---|---|
| `--target` with `--python-platform` Windows puts the exe in `bin/`. | Correct, on every host. | Spike with uv 0.11.26: `<dir>/bin/giraph.exe`, same bytes as the archive exe. uv source `crates/uv-python/src/target.rs` (tag 0.11.26): `scripts: self.0.join("bin")`, with no platform condition. |
| `uv tool install` on Windows puts `.data/scripts/giraph.exe` on `PATH` as `giraph`. | Correct. | uv source `crates/uv-tool/src/lib.rs`, `entrypoint_paths`: every `RECORD` entry under the scripts directory is an executable, named by its file name. `crates/uv/src/commands/tool/common.rs` line 907: on Windows uv copies the file to the tool bin directory. `PATHEXT` then finds `giraph.exe` as `giraph`. maturin wheels with `bindings = "bin"` use the same layout. |
| A wheel with only `.data/scripts/<exe>` installs as a uv tool. | Correct. | The Linux and macOS jobs prove it. A spike of `uv tool install --python-platform x86_64-pc-windows-msvc` with the Windows wheel gives `Installed 1 executable: giraph.exe` and a receipt entry `{ name = "giraph.exe" }` (see F1). |
| The zip mode 0755 is harmless for Windows. | Correct. | `ZipInfo.create_system` is 3 (Unix) on the Linux build host. Installers apply the Unix mode only on POSIX. On the Linux runner the mode makes the installed file executable. |
| `RECORD` is correct. | Correct. | The spike wheel has one line for each file, with the URL-safe base64 SHA-256 without padding and the size, and `RECORD,,` for itself. The `.dist-info` entries come after `.data`. uv rewrites `RECORD` at install (`../../../bin/giraph.exe`). |
| `win_amd64` is the tag for `x86_64-pc-windows-msvc`. | Correct. | The spike installs `win_amd64` and refuses `win32`, `win_arm64`, and `manylinux_2_39_x86_64`. uv also accepts `any` (see F6). |
| The `messense/cargo-xwin` image has `python3`. | Yes, but only through dependencies. | Image config of the pinned digest (amd64): `rust:1.89.0` on Debian trixie with `buildpack-deps`. `libglib2.0-dev` needs `libglib2.0-dev-bin`, then `libgio-2.0-dev-bin`, then `python3` (packages.debian.org, trixie). No layer installs `python3` by name. The apt line of D3 is a no-op that makes the dependency explicit. Keep it. |
| The `.uv-linux` template runs in that image. | Yes. | Debian trixie has glibc 2.41. The uv Linux binary needs glibc 2.17 or newer. `curl`, `sha256sum`, and `tar` are in the image. See F9 for the YAML. |
| The Wine run of the installed exe adds a check. | No. | See F5. |
| uv needs an interpreter for `--python-platform`. | Yes. | Spike without `python3` on `PATH`: `No interpreter found`, exit 2. |

## Findings

### F1 — MAJOR — D2, "Wheel smoke test": a cross-platform `uv tool install` tests more with less code

Problem: D2 discards only "a uv tool install under Wine". It does not consider `uv tool install --python-platform x86_64-pc-windows-msvc` on the Linux runner. The spec then requires `uv pip install --target`, which skips the tool code: the executable discovery from `RECORD`, the tool bin directory, and the receipt. That code decides if `giraph.exe` reaches `PATH` on Windows. It also gives `smoke-wheel.sh` a second install mode.

Evidence: uv 0.11.26 on macOS, offline, empty directories, the spike Windows wheel. `uv tool install --python-platform x86_64-pc-windows-msvc --offline --no-index --find-links <dir> giraph==1.2.0` gives exit 0 and `Installed 1 executable: giraph.exe`. `UV_TOOL_BIN_DIR/giraph.exe` links to the tool environment, with the archive bytes. The receipt holds `entrypoints = [{ name = "giraph.exe", ... }]`. `--python-platform` exists for `uv tool install` in 0.11.26 with no preview flag.

Fix:
- In D2 and in the spec, use the command of the Linux and macOS case plus `--python-platform x86_64-pc-windows-msvc`, into the same empty directories.
- Check that `$UV_TOOL_BIN_DIR/giraph.exe` exists and that its real path has the bytes of `giraph.exe` of the archive.
- Keep one branch in `smoke-wheel.sh` on `*-windows-*`. It sets the binary name, the platform flag, and the runner. Do not move uv or Wine knowledge into `wheel.py`.
- Add the discarded alternative `uv pip install --target` with its reason: it checks the tag and the layout, but not the tool executables.
- Change Risk 1: the cross-platform install tests the tool code, but not the Windows scheme (`Scripts\`) and not the copy to the bin directory. Task 4.3 covers those.
- Note the trade-off: a later uv can refuse a cross-platform tool install. The uv pin makes that change visible at the next pin update.

### F2 — MAJOR — D1, D4, "Python wheels": the seam "triples from `wheel.py` only" does not exist

Problem: D1 says that `publish.sh` and `smoke-wheel.sh` take the triples and the names from `wheel.py` only, and that no script keeps its own list. `wheel.py` has no command that lists the triples. Today the release triples have four lists:
- `TRIPLES` in `wheel.py` (two triples);
- the `archives` array and the wheel loop `for t in aarch64-apple-darwin x86_64-unknown-linux-gnu` in `publish.sh` (lines 48 and 53);
- the loop in `smoke.sh` (line 16);
- `mkdist` and `FILES` in `test-publish.sh`.

`publish.sh` also encodes the count two in seven places: `for i in 0 1` (lines 78, 175, 224, 237, 253), `present=("" "")` (line 223), and `has_wheel 0 || has_wheel 1` (line 202). The messages say "both wheels".

The spec delta says that `wheel.py` "SHALL be the only owner of the three targets". That conflicts with "Release targets", the owner of the target set, and with the lists in `smoke.sh` and `publish.sh`.

Evidence: `ci/scripts/wheel.py` `main` has the commands `pep440`, `name`, `parse`, and `build` only. A scratch copy of `publish.sh` with the seven loops changed to `"${!wheels[@]}"` passes 41 of 47 cases of `test-publish.sh` (F3 lists the other six).

Fix:
- Add `wheel.py triples` (one triple for each line, in `TRIPLES` order). Let `publish.sh` build `wheels`, `wsha`, and `wmd5` from it. Loop over `"${!wheels[@]}"` everywhere. Change "both wheels" to "all wheels".
- Let `publish.sh` build `archives` from the same list. Every target now has a wheel, so one list in `publish.sh` is enough. Name this coupling in D1.
- Keep the loop of `smoke.sh`. It is the archive smoke test and runs before `wheel.py`. Change the D1 sentence to "no script keeps its own list of wheel targets", and name the lists that stay.
- Spec wording: "`wheel.py` SHALL be the only owner of the wheel targets, of their platform tags, and of the binary path in the wheel".
- The binary name in `smoke-wheel.sh` can use the same `case` line as `smoke.sh`. The name is a fact of the package. A `wheel.py` command for one string adds an interface with no gain.

### F3 — MAJOR — D4, task 3.1: `test-publish.sh` encodes request numbers

Problem: task 3.1 says only "`test-publish.sh` expects three wheels". Five cases inject a fault after a fixed request number or a fixed upload number. A third wheel moves every later request by one. A fix that only changes the expected call strings makes the cases test other gaps. `create-answer-other-commit` then moves the tag before step 5, so no case tests step 7.

Evidence: the scratch copy with three wheels (F2) fails these cases:
- `tag-moved-between-uploads-and-create` (`move_after 12`): the tag now moves between the second and the third wheel upload.
- `create-answer-other-commit` (`move_after 14`): step 5 now fails instead of step 7. The message `created at commit` is missing.
- `one-wheel-stored-answer-lost-retry` (`pypi_upload_fail at 2`): the stored wheel is now the second of three, so the retry uploads one wheel.
- `wheel-deleted-during-run` (`pypi_clear_after 12`): the delete now happens inside step 4b.
- `create-409-wheels-missing` (`pypi_clear_after 14`): the delete now happens before step 5, not after it.
- `windows-wheel-is-a-stray-file`: the Windows wheel is now required.

Fix: derive the numbers from the wheel count, for example `nw=3`, last wheel upload `$((10 + nw))`, step 5 `$((12 + nw))`, last wheel `at: nw`. With three wheels the values are 13, 15, 13, 15, and 3. Replace the stray-file case with the scenario "Missing Windows wheel". Add a case for "Windows wheel missing from the registry". `fake_gitlab.py` needs no change.

### F4 — MAJOR — Risks, task 4.3: the only real Windows check cannot run in the stated order

Problem: task 4.3 runs `uv tool install giraph --default-index giraph=<registry URL>` on Windows before the first release with the Windows wheel. The registry gets a Windows wheel only when a publish job runs for a tag. Before that, uv resolves the newest final version, which has no `win_amd64` wheel, and fails. So the check cannot pass at that time, or a person skips it. This check is the only one that covers the Windows scheme (`Scripts\`) and the copy to the bin directory (F1).

Fix:
- Before the first release, run the check on the wheel artifact of a dry-run pipeline. In PowerShell, run `uv tool install --offline --no-index --find-links <dir> giraph==<pep440>`, then `giraph --version`, then `giraph install` in a test repository.
- After the first release, run the registry command once more. Alternatively, publish a pre-release tag first and run `uv tool install giraph==<rc> --default-index ...`.
- Also run `uv tool upgrade giraph` once, because F11 names a Windows failure mode of the upgrade.

### F5 — MINOR — D2 step 3, "Wheel smoke test": the Wine run of the installed exe adds no check

Problem: step 2 compares the bytes of the installed exe with the archive exe. `smoke.sh` already ran those bytes under Wine in the same job. Wine ignores the file mode and the path. No install step can change the bytes after the comparison. The run costs a second Wine prefix start, and Wine can be unstable. For Linux and macOS, the `--version` run checks the executable mode through the bin link. For Windows that mode does not matter.

Fix: remove step 3 and the matching spec sentence. If the owner wants to keep it, state in D2 that it is redundant by design.

### F6 — MINOR — D2, "Wheel smoke test" scenarios: two scenarios state uv behaviour that is false or untested

Problem: the scenario "Wrong Windows platform tag" says that uv refuses every tag other than `win_amd64`. uv accepts `py3-none-any` for `x86_64-pc-windows-msvc`. D2 says the same. The scenario "Wheel refused for another platform" describes uv, not giraph, and no task tests it.

Evidence: the spike installs `giraph-1.2.0-py3-none-any.whl` with `--python-platform x86_64-pc-windows-msvc`. It refuses `win32`, `win_arm64`, and `manylinux_2_39_x86_64`.

Fix: narrow the scenario to "a tag that `x86_64-pc-windows-msvc` does not support, for example `win32` or `win_arm64`". In D2, write "uv refuses a wheel whose tag the platform does not support". Remove the refusal scenario. `test_wheel.py` pins the name `win_amd64`. If the owner wants a check in the job, `smoke-wheel.sh` can run the same install with `--python-platform x86_64-unknown-linux-gnu` and expect a failure. That check also refuses `any`.

### F7 — MINOR — D4: the reason for "no new model" is not correct

Problem: D4 says that the archived model treats the wheels of a run as one set. The model has fixed targets `{"lin", "mac"}` and fixed steps `up1`, `up2`, `wh1`, `wh2`. It also never had the third archive of `add-windows-target`. The result holds (see the TLC table), but only after a run with a third target.

Fix: in D4, refer to this `design.tla` with `NTargets`, the regression of 25,949 states, and the table. Task 1.1 is then done.

### F8 — MINOR — model bounds, outside this change: a manual create during a stale publish job

Problem: with six actions of a person, `BadIsFlagged` fails for two targets and for three targets with the same trace. A job uploads the files and fails at step 4b. A person deletes the tag and pushes it at a second commit, and a second job starts. The person deletes the tag again, pushes it at the first commit, and creates the release by hand. The second job still holds the resource group and overwrites a generic file. Later it fails at step 5, and no job flags the release. The archived bound of five actions hides this trace.

Evidence: `design-wide.cfg` (three targets) and `design-wide-n2.cfg` (two targets) both fail `BadIsFlagged`. `design-wide-nomanual.cfg` passes with 169,247 states.

Fix: no change in this proposal. Record in `design.md` that the trace exists before this change and is in the trust boundary D9 of `publish-gitlab-release`. A follow-up can tell the person to create a release by hand only when no publish job runs.

### F9 — MINOR — D3: `extends` replaces `before_script`

Problem: D3 says that the Windows build job "adds the `.uv-linux` template". GitLab merges `extends` by key and replaces arrays. If `build-windows` lists `.uv-linux` in `extends`, its `before_script` replaces the one of `.windows`. Then `rustup toolchain install` and `rustup target add x86_64-pc-windows-msvc` do not run.

Fix: in D3, write the composition that `build-linux` uses: `before_script: [!reference [.windows, before_script], !reference [.uv-linux, before_script]]`. The `python3` apt install of D3 is a no-op in the pinned image. Keep it and say that it makes the dependency explicit.

### F10 — MINOR — spec Purpose and stale text

Problem: a delta of MODIFIED requirements cannot change the Purpose. The Purpose of the base spec says "one Python wheel for the Linux target and one for the macOS target" and "The Windows target has no wheel". After the archive, the Purpose contradicts the requirements. Other places still say "no Windows wheel" or "two wheels".

Evidence: the Purpose of `openspec/specs/release-packaging/spec.md`. `README.md` lines 76 and 104. `docs/release.md` lines 5, 76, 87, and 168. `.gitlab-ci.yml` lines 3 to 5 and 292 to 293. `publish.sh` lines 3, 47, and 198 to 209. `wheel.py` line 24. `test-publish.sh` lines 391 to 393. `test_wheel.py`: the Windows triple is the unknown triple in three tests, and the mode check uses `endswith("/giraph")`.

Fix: add a task that edits the Purpose when the change is archived. Add the listed places to tasks 2.1, 3.1, and 3.3. Use `aarch64-pc-windows-msvc` as the unknown triple in `test_wheel.py`.

### F11 — MINOR — "Install documentation": Windows details

Problem: the requirement asks for "the same `uv tool install` command for Windows". The README form sets the credentials with bash syntax, which PowerShell does not accept. The documentation does not name these Windows facts:
- `uv tool update-shell` puts the tool bin directory on `PATH`.
- The first version with a Windows wheel. uv on Windows finds no wheel for older versions.
- Windows on ARM64 with an ARM64 Python gets no wheel. The person must use an x86_64 Python or the archive.
- On Windows, uv copies `giraph.exe` into the bin directory (uv source, line 907). Windows locks a running exe, so `uv tool upgrade giraph` fails while `giraph watch` or the query server runs.

Fix: show the PowerShell form (`$env:UV_INDEX_GIRAPH_USERNAME = "<user>"`). Name the first version with the Windows wheel. Add the ARM64 note and the note "stop `giraph watch` and the query server before `uv tool upgrade`".

## Seams and data flow

- `wheel.py` owns the wheel targets, the platform tags, the PEP 440 map, and the wheel layout. With F2 it also gives the target list to `publish.sh`.
- `smoke-wheel.sh` owns the install check. It branches once on the triple for the binary name, the uv platform flag, and the runner (F1, F5).
- `smoke.sh` keeps its own archive triple list. It is the archive smoke test.
- `publish.sh` keeps the protocol. Only the count changes, so the change belongs in its loops and not in a new step. The model confirms that the protocol needs no new guard.
- The deltas agree with the requirements that they do not change: "Release targets" (three archives), "Package smoke test" (Wine, no `giraph index`), "Continuous integration gate" (three builds, script tests), and "Package contents and names" (`giraph.exe`). The only conflict is the Purpose (F10) and the ownership wording (F2).
