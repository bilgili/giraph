## 1. Design gate

- [x] 1.1 Run the design review (Opus, xhigh effort) and fold findings R1 to R15 into `design.md` (revision 2).
- [x] 1.2 Run the TLA+ model of the protocol across runs (`design.tla`, `design.cfg`, `m-*.cfg`). Fold each counter-example into `design.md` (revision 3, design D7, D10).
- [x] 1.3 Run `openspec validate add-release-packaging --strict`.

## 2. Repository files

- [x] 2.1 Add `rust-toolchain.toml` (exact channel `1.99.1`, components `rustfmt` and `clippy`) and `rust-version` in `[workspace.package]` (design D11).
- [x] 2.2 Decide the build profile (design D3). Measured: `strip` saves 1.7%, so the package uses `--release` and the workspace adds no profile.
- [x] 2.3 Add `about.toml` and `about.hbs` for `cargo about`, with the list of accepted licenses (design D9). List the licenses of the current dependency graph. Stop and report a license that is not permissive.
- [x] 2.4 Add `.github/scripts/floors.sh` (macOS floor 14.0, glibc floor 2.39).
- [x] 2.5 Add `.github/scripts/package.sh <output-dir>` (design D2, D9).
- [x] 2.6 Add `.github/scripts/smoke.sh <archive>` (design D8).
- [x] 2.7 Add `.github/scripts/publish.sh <dist-dir>` and `.github/scripts/test-publish.sh` with a fake API server (design D7, G2, G3, G5).
- [x] 2.8 Run `shellcheck` on all scripts.

## 3. Workflows

- [x] 3.1 Add `.github/workflows/ci.yml` with the triggers `pull_request`, `push` to `main`, and `workflow_call` with the optional secret `GRAMMARS_TOKEN` (design D5, D7, D12).
- [x] 3.2 Add `.github/workflows/release.yml` with the jobs `check-version`, `ci`, `build`, and `publish` (design D1, D5, D6, D7).
- [x] 3.3 Run `actionlint` on both workflows.

## 4. Documentation

- [x] 4.1 Add `docs/release.md` in Simplified Technical English: how to cut a release, the dry run, the secret and the token scope, the checks before publishing a draft, the platform floors, `git` 2.31 on `PATH`, Windows through WSL2, and the fork limit (design D5, D6, D7).

## 5. Verification

- [x] 5.1 Run `package.sh` and `smoke.sh` on this machine. Read `minos` of the binary and of one C object (`ar x` on the vendored grammar library, then `otool -l`) and check that both equal the macOS floor.
- [x] 5.2 Run `package.sh` and `smoke.sh` in an Ubuntu 24.04 container (Colima). Read the highest `GLIBC_` symbol version with `objdump -T` and check it against the floor.
- [x] 5.3 Record the sizes of the binary and the archive in `docs/release.md`. Keep `strip` only if the gain is large (design D3). Result: 2.9 MB of 173.6 MB, so no `strip`.
- [x] 5.4 Run the full test suite ten times in a row in the container with `--cpus 2`. Record `du -sh target` and each failure. If a run fails, fix the timing tests or widen the deadlines before the gate goes live (design D12). Result: 548 of 549 passed in 10 of 10 runs; the one failure was a Linux-only SQLite bug (fixed in b47b524). No timing test failed.
- [x] 5.5 Add a check for `uses:` references that are not full commit SHAs, and run it on both workflows.
- [x] 5.6 Read the GitHub documentation for the release list (does it return drafts?), the shape of `upload_url`, and the availability of immutable releases. Result: the list returns drafts to a token with write access; `upload_url` has the form `https://uploads.github.com/repos/{owner}/{repo}/releases/{id}/assets{?name,label}`; `GET /commits/refs/tags/{tag}` peels an annotated tag; the endpoint for immutable releases exists on the repository and the setting is off.

- [x] 5.7 Run the full test suite three times in the Linux container after the SQLite fix. Result: 549 passed, 0 failed in 3 of 3 runs.

## 6. Merge gate

- [x] 6.1 Run the Codex review. Codex was unavailable (usage limit until 2026-11-05), so an independent Opus review replaced it: 0 blockers, 4 major, 13 minor findings, all folded in (design revision 3 and the follow-up commit). Run Codex before the merge when it is available again.
- [x] 6.2 Merge into `main` after the user agrees. Done on the request of the user (merge commit on `main`, then pushed to the private repository bilgili/gitgraph). Codex had not reviewed it: run the Codex review after 2026-11-05.
- [x] 6.3 After the repository is on GitHub: run the release workflow by hand (dry run) before the first tag. Run 41039342087: all jobs passed and `publish` was skipped.
- [x] 6.4 Push the first tag `v0.1.0` and check the draft. Run 41042498632: `publish` created a complete draft (five assets, checksums verify, notes `built from aa5a461…`). The real GitHub reports the `tag_name` of a draft as `untagged-<hash>`. The upsert of G3 missed such a draft, so a re-run would have created a second draft. Fixed: the script selects a draft by its name. Test 12 of `test-publish.sh` covers it, and the fake server now behaves like GitHub.
