# Release packages

This document describes how the self-hosted GitLab builds the giraph packages and creates the GitLab release. It also describes how to cut a release. The OpenSpec changes `add-release-packaging`, `gitlab-release-pipeline`, and `publish-gitlab-release` hold the design.

The GitLab pipeline in `.gitlab-ci.yml` runs the version check, the gate, the three builds with their smoke tests, and `ci/scripts/publish.sh`. A push of a tag runs all of them. A push to the default branch `develop` runs the same jobs without the publish job. A pipeline that a person starts by hand is the dry run. It also runs the same jobs without the publish job.

## Branches

- `develop` is the development branch and the default branch on GitLab. All work, the pipeline, and the release tags are on `develop`.
- `main` is the clean branch. It has no development files and no pipeline. Nobody commits to `main` directly.

These paths exist only on `develop`:

- `openspec/`
- `.omc/`
- `ci/`
- `.gitlab-ci.yml`
- `docs/superpowers/`

To update `main`, merge `develop` into `main` and remove the development paths in the merge commit:

```bash
git switch main
git merge --no-ff --no-commit develop
git rm -r -q --ignore-unmatch openspec .omc ci .gitlab-ci.yml docs/superpowers
git commit -m "Merge develop into main"
git push origin main
```

A merge conflict on a development path is a modify/delete conflict. The `git rm` step resolves it. Do not commit until `git ls-files openspec .omc ci .gitlab-ci.yml docs/superpowers` prints nothing.

## Packages

| Package | Built on | Minimum system |
|---|---|---|
| `giraph-<version>-x86_64-unknown-linux-gnu.tar.gz` | Ubuntu 24.04 | glibc 2.39 (Ubuntu 24.04 or newer, Debian 13 or newer) |
| `giraph-<version>-aarch64-apple-darwin.tar.gz` | macOS 26 | macOS 14.0 on Apple silicon |
| `giraph-<version>-x86_64-pc-windows-msvc.tar.gz` | Linux, with cargo-xwin | Windows 10 version 1803 or newer on x86_64, with Git for Windows 2.31 |

The Windows package holds `giraph.exe`. The Linux runner builds it in the image `messense/cargo-xwin`. `.gitlab-ci.yml` pins the image by digest. The variables `XWIN_CRT_VERSION` and `XWIN_SDK_VERSION` pin two downloads of cargo-xwin. These are the Microsoft Visual C++ (MSVC) C runtime and the Windows software development kit (SDK). The build links the C runtime statically, so the binary needs no Visual C++ redistributable. `smoke.sh` fails when `giraph.exe` imports `vcruntime140.dll`, `msvcp140.dll`, or `api-ms-win-crt-*`. The feature `embed` is not available on Windows.

Size: the binary has 173 MB on Linux and macOS, and each archive has 19 MB. The parse tables of the grammars take most of the space. Measured on the Linux binary: the highest glibc symbol is `GLIBC_2.39`, which equals the floor.

The package needs `git` 2.31 or newer on `PATH`. The package holds the executable, the file `THIRD_PARTY_NOTICES`, and the file `THIRD_PARTY_LICENSES.md`. The executable is `giraph` for Linux and macOS, and `giraph.exe` for Windows. The file `THIRD_PARTY_LICENSES.md` lists the license of every Rust crate in the executable.

The package has the default features only. The features `embed`, `vector-postgres`, and `all-languages` need a build from source.

The file `ci/scripts/floors.sh` holds the minimum versions and the list of forbidden Windows imports. Change a minimum there. The smoke test fails when a binary does not match the file.

## Windows jobs and their limits

Three jobs run in the Windows image: `clippy-windows` and `test-windows` in the gate, and `build-windows` in the build stage. The job `clippy-windows` catches a Unix-only call in a new commit. The job `test-windows` runs the unit tests of the `giraph` library under Wine. The job `build-windows` runs `package.sh` and `smoke.sh`. The job `publish` needs `build-windows`. The job `publish` fails when the Windows archive is missing.

Wine is a compatibility layer for Windows programs, and it is not Windows. These limits apply:

- Wine has no Git for Windows. The continuous integration (CI) pipeline runs no integration test on Windows.
- The smoke test checks the header of `giraph.exe` for the PE32+ x86-64 format. PE means Portable Executable. The test also checks the import table, and it runs `giraph.exe --version` under Wine. It runs no `giraph index`.
- Wine cannot test the enforcement of a discretionary access control list (DACL). It also cannot test console events, elevation, file ids on ReFS (Resilient File System), cloud placeholders, or the rename and delete of an open file.
- A test that fails only because of a Wine defect has `#[cfg_attr(wine, ignore)]` and a reason. The job `test-windows` sets `--cfg wine`.

A native Windows runner can close this gap in a later change. Until then, do the manual check below before the first release with the Windows target.

### Manual check on Windows

1. Start a hook that is in a write section. Press Ctrl+C. Repeat with Ctrl+Break. Repeat with a close of the window. Do this in conhost, in Windows Terminal, and in Git Bash (mintty).
2. Run giraph elevated on one worktree. Run giraph not elevated on the same worktree.
3. Use a worktree on a Dev Drive (ReFS). Use a second worktree in a OneDrive folder.
4. Check that the stderr lines of the worker reach the terminal.
5. Start a watcher. Run `git worktree remove` while the watcher runs.
6. Start the Model Context Protocol (MCP) server. Replace `WORKING.jsonl` while the server reads it.
7. Corrupt one slot of the index store. A slot is one SQLite database file. Check that giraph rebuilds the slot.
8. Check that no console window shows for each watcher cycle.

## One-time setup on GitLab

GitLab is the Community Edition at `gitlab.example.com`. It has no pull mirror, so the local clone pushes to GitLab.

1. Create the private projects `root/giraph` and `root/giraph-grammars`.
2. Protect the tags `v*` in both projects (Settings, Repository, Protected tags). Let only maintainers create them. The publish job runs only for a protected tag.
3. In `root/giraph-grammars`, add `root/giraph` to the job token allowlist (Settings, CI/CD, Job token permissions). The submodule checkout of the pipeline uses the job token of `root/giraph`.
4. In `root/giraph`, set "Minimum role to use pipeline variables" to "No one allowed" (Settings, CI/CD, Variables). A pipeline variable has a higher priority than the predefined variable `CI_API_V4_URL`. A person could then set that variable to another host, and the job token would go to that host. The setting closes this path.
5. Add the remotes:

   ```bash
   git remote add gitlab https://gitlab.example.com/root/giraph.git
   git -C third_party/grammars remote add gitlab https://gitlab.example.com/root/giraph-grammars.git
   ```

6. Push `develop` of `root/giraph` and `main` of `root/giraph-grammars` to `gitlab`. Push the grammar commit before a giraph commit that uses it. Make `develop` the default branch of `root/giraph`, and protect it (Settings, Repository). The Mac runner runs only for protected branches and tags.
7. Install `gitlab-runner` and `rustup` on the Mac with Homebrew.
8. Register the Mac runner. It is a project runner of `root/giraph` with the `shell` executor, the tag `macos-arm64`, "Run untagged jobs" off, and "Protected" on. Set `concurrent = 1` in `~/.gitlab-runner/config.toml`. The Mac jobs put the rustup proxies first in `PATH` themselves, because the login shell puts the Homebrew Rust first. Run `gitlab-runner install` as your user. Then run `gitlab-runner start`. The runner then starts at login.

The publish job needs no variable and no secret. It uses the job token of the pipeline.

The Mac runner runs every job as your user, so the build scripts and tests of every crate can read your files. Keep the Mac awake and the runner online during a release. GitLab drops a pending job after one hour when no runner of its tag is online.

## Trust boundary

The job token of every job in a pipeline acts as the person who pushed the tag. It can call the releases application programming interface (API) and the package API of `root/giraph`. Every job that runs `cargo test` or a build script holds this token.

A person who can push a protected tag already controls the build scripts and the tests. The project accepts this risk. The setting in step 4 of the setup keeps the token on the GitLab host.

A GitLab release is not immutable. A maintainer can change the release and the files in the package registry after publication. A bad release needs a new version or an edit by a maintainer.

## Cut a release

1. Set the new version in `[workspace.package]` of `Cargo.toml`. Run `cargo check` to update `Cargo.lock`.
2. Add the section `## [X.Y.Z] - <date>` to `CHANGELOG.md`. The publish job copies this section into the release notes. The job fails when the section is missing. A tag with a suffix (`v0.2.0-rc.1`) needs its own section, for example `## [0.2.0-rc.1]`.
3. Commit `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md` to `develop`.
4. Push `develop` to `gitlab`.
5. Wait for the pipeline of the push. It must pass.
6. Run the dry run if you want a second check. In GitLab, open Build, Pipelines, and choose "Run pipeline" on `develop`. The dry run builds, tests, and smoke-tests all three packages. It creates no release.
7. Create an annotated tag and push it to `gitlab`:

   ```bash
   git tag -a v0.1.0 -m v0.1.0
   git push gitlab v0.1.0
   ```

   Create the tag on `develop`, because `main` has no pipeline. The tag must be `v` plus the version of `Cargo.toml`. A tag with a suffix makes a pre-release.
8. Wait for the pipeline of the tag. It runs the version check, the gate, the three builds, and the publish job. The publish job creates the release.
9. Open the release page `https://gitlab.example.com/root/giraph/-/releases`. Check these points:
   - The release has seven files: three archives, three `.sha256` files, and `SHA256SUMS`.
   - The first line of the notes reads `built from <commit>`.
   - The commit in that line equals the commit of the tag. Run `git ls-remote gitlab "refs/tags/v0.1.0^{}"`.
   - The notes below the first line match the section of `CHANGELOG.md`.
10. Download `SHA256SUMS` and the archives. The project is private, so sign in to the release page in a browser, or send the header `PRIVATE-TOKEN` with `curl`. Then run `sha256sum -c --ignore-missing SHA256SUMS`.

## When a job fails

- Retry the failed job from the page of the GitLab pipeline. A test that fails once on a slow runner can pass on the second run. Find the cause when it fails twice.
- A retry of the publish job is safe when the tag is unchanged. The job uploads the files again. It creates the release only when no release exists. When a release exists for the same commit, the job ends with success and writes nothing.
- If the publish job says to delete the release and the tag, and to push the tag again, the tag points at another commit than the release. Delete the release on the GitLab release page. Delete the tag on the GitLab tag page, because GitLab refuses to delete a protected tag with `git push`. Then push the tag again.
- If an upload fails with status 400, the registry does not allow duplicate package files. A re-run after a partial upload then fails at the first file. Allow duplicate generic package files in the package settings, or delete the package files of that version in the package registry. Then retry the job.
- If the publish job says that `CHANGELOG.md` has no section for the version, add the section and commit it. Then delete the tag on the GitLab tag page. Then create the tag again at the new commit.
- If the macOS jobs stay pending, the Mac sleeps or the runner is down. Run `gitlab-runner status`. After one hour GitLab drops them. Then retry the dropped jobs in the pipeline of the tag. A new pipeline from the web page never publishes.
- If a job says that `third_party/grammars` is empty, check the job token allowlist of `root/giraph-grammars`. Then push the grammar commit to `gitlab`.

## Use a package

```bash
sha256sum -c --ignore-missing SHA256SUMS
tar -xzf giraph-<version>-<target>.tar.gz
```

Put the `giraph` binary on `PATH`.

On Windows, `tar.exe` of Windows 10 extracts the archive. Check the checksum with `certutil -hashfile <archive> SHA256` or `Get-FileHash -Algorithm SHA256 <archive>`. Put `giraph.exe` on `PATH`.

On macOS, a browser adds a quarantine flag to the download. The package is not signed, so macOS blocks the binary. Remove the flag:

```bash
xattr -d com.apple.quarantine giraph
```

Downloads with `curl` have no flag. A private project needs a token: `curl -L --header "PRIVATE-TOKEN: <token>" -O <link of the file>`.
