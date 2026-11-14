# Release packages

This document describes how the self-hosted GitLab builds the giraph packages and creates the GitLab release. It also describes how to cut a release. The OpenSpec changes `add-release-packaging`, `gitlab-release-pipeline`, `publish-gitlab-release`, and `publish-uv-wheels` hold the design.

The GitLab pipeline in `.gitlab-ci.yml` runs the version check, the gate, both builds with their smoke tests, and `ci/scripts/publish.sh`. A push of a tag runs all of them. A push to the default branch `develop` runs the same jobs without the publish job. A pipeline that a person starts by hand is the dry run. It also runs the same jobs without the publish job.

## Branches

- `develop` is the development branch and the default branch on GitLab. All work, the pipeline, and the release tags are on `develop`.
- `main` is the clean branch. It has no development files and no pipeline. Nobody commits to `main` directly.

These paths exist only on `develop`:

- `openspec/`
- `.omc/`
- `ci/`
- `.gitlab-ci.yml`
- `docs/superpowers/`

Before you update `main`, check the name `giraph` on public PyPI. The README on `main` tells people to install with uv. Another person can register the free name and attack a person who uses the wrong uv option (setup step 10). This command must print `200`:

```bash
curl -s -o /dev/null -w '%{http_code}\n' https://pypi.org/pypi/giraph/json
```

The project page on PyPI must name the owner of `root/giraph`. Do not update `main` until both are true.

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

There is no Windows package. The code uses Unix-only interfaces. Windows users run the Linux package in WSL2 (Windows Subsystem for Linux).

Size: the binary has 173 MB on both systems, and each archive has 19 MB. The parse tables of the grammars take most of the space. Measured on the Linux binary: the highest glibc symbol is `GLIBC_2.39`, which equals the floor.

The package needs `git` 2.31 or newer on `PATH`. The package holds the binary `giraph`, the file `THIRD_PARTY_NOTICES`, and the file `THIRD_PARTY_LICENSES.md`. The second file lists the license of every Rust crate in the binary.

The package has the default features only. The features `embed`, `vector-postgres`, and `all-languages` need a build from source.

The file `ci/scripts/floors.sh` holds the two minimum versions. Change a minimum there. The smoke test fails when a binary does not match the file.

## Wheels

The release also has two wheels. A wheel is the Python package format that uv (the Python package manager) installs. The wheel holds the binary of the archive, byte for byte. No Python code runs when a person runs `giraph`.

| Wheel | Platform tag |
|---|---|
| `giraph-<pep440>-py3-none-manylinux_<GLIBC_MAX>_x86_64.whl` | glibc floor of `ci/scripts/floors.sh` |
| `giraph-<pep440>-py3-none-macosx_<MACOS_MIN>_arm64.whl` | macOS floor of `ci/scripts/floors.sh` |

`<pep440>` is the version in the PEP 440 form (Python Enhancement Proposal 440). For the floors of today the platform tags are `manylinux_2_39_x86_64` and `macosx_14_0_arm64`. The file `floors.sh` is the only owner of the floors, so a change there changes the tags.

The pipeline makes and checks the wheels in this order:

1. Each build job runs `smoke.sh` on the archive.
2. The job runs `ci/scripts/wheel.py build` on the archive. The wheel holds the tested binary.
3. The job runs `smoke-wheel.sh`. It installs the wheel with a uv that the pipeline pins by SHA-256 digest. It checks the version and the bytes of the installed binary.
4. The publish job uploads the wheels to the PyPI registry of `root/giraph`. This happens before the release is created.
5. Before and after the upload, the script reads the simple index of the package `giraph`. The index lists each file with its digest. The wheel check passes when the index holds no file of the version other than the two wheels, and each wheel has the digest of the run. A file of the version is a file whose name starts with `giraph-<pep440>-` or `giraph-<pep440>.`. The check does not see another spelling of the version, such as `giraph-1.2-` for `1.2.0`.

A green publish job means that the registry held both wheels of its run, with their digests, at the end of the job. Users install the wheels as described in the README, section "With uv".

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

9. Turn off PyPI request forwarding for the instance and for the namespace `root`. With forwarding on, GitLab redirects a request for a missing package to public PyPI. Then uv can install a file from public PyPI. The REST API of the Community Edition does not take this setting. Use `gitlab-rails`. This was done on 2026-11-14:

   ```ruby
   ApplicationSetting.current.update!(pypi_package_requests_forwarding: false)
   ```

   The namespace `root` is a user namespace, so it has no settings page for this. Check its package setting with `gitlab-rails` too. It must print `false`:

   ```ruby
   Project.find(27).namespace.package_settings.pypi_package_requests_forwarding
   ```

   Run both commands in the GitLab container: `ssh root@192.0.2.10 'pct exec 107 -- gitlab-rails runner "<command>"'`. GitLab keeps the old value in a cache for about one minute. After that, a read of a package that the project does not hold must answer 404, not 302.
10. Register the name `giraph` on public PyPI. This stops another person from registering it.
11. Create a deploy token for users in `root/giraph` (Settings, Repository, Deploy tokens). Give it the scope `read_package_registry` only. Give the user name and the token to the people who install with uv.
12. Protect the PyPI package `giraph` in `root/giraph` (Settings, Packages and registries, Protected packages). Set the package type PyPI, the name pattern `giraph`, and the minimum role for push Maintainer. Then only a job of a pipeline that a Maintainer or Owner starts can upload a wheel. This was done on 2026-11-14 (rule 2). Check it:

   ```bash
   curl --header "PRIVATE-TOKEN: <token>" https://gitlab.example.com/api/v4/projects/27/packages/protection/rules
   ```

The publish job needs no variable and no secret. It uses the job token of the pipeline.

The Mac runner runs every job as your user, so the build scripts and tests of every crate can read your files. Keep the Mac awake and the runner online during a release. GitLab drops a pending job after one hour when no runner of its tag is online.

## Trust boundary

The job token of every job in a pipeline acts as the person who pushed the tag. It can call the releases application programming interface (API) and the package API of `root/giraph`. Every job that runs `cargo test` or a build script holds this token.

A person who can push a protected tag already controls the build scripts and the tests. The project accepts this risk. The setting in step 4 of the setup keeps the token on the GitLab host.

The same job token can upload a wheel to the PyPI registry. A job token of any pipeline of the project can upload a wheel of a higher version, or a wheel of the same version with a tag that uv prefers. uv then installs that wheel for every person, also on `uv tool upgrade`. The wheel check detects a foreign file of the version of the run, during the run. It cannot see a later write or another version. The protection rule of setup step 12 limits this risk to the pipelines of a Maintainer or Owner. The project accepts the remaining risk, as for the generic files, but here the foreign file wins the resolution.

A GitLab release is not immutable. A maintainer can change the release and the files in the package registry after publication. A bad release needs a new version or an edit by a maintainer.

## Cut a release

1. Set the new version in `[workspace.package]` of `Cargo.toml`. Run `cargo check` to update `Cargo.lock`.
2. Add the section `## [X.Y.Z] - <date>` to `CHANGELOG.md`. The publish job copies this section into the release notes. The job fails when the section is missing. A tag with a suffix (`v0.2.0-rc.1`) needs its own section, for example `## [0.2.0-rc.1]`. The only allowed suffixes are `-alpha.N`, `-beta.N`, and `-rc.N`. The version job maps the version to PEP 440, and it fails for any other suffix. The first release with wheels must be a final version. uv installs a pre-release only when no final version exists or when the person asks for it.
3. Commit `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md` to `develop`.
4. Push `develop` to `gitlab`.
5. Wait for the pipeline of the push. It must pass.
6. Run the dry run if you want a second check. In GitLab, open Build, Pipelines, and choose "Run pipeline" on `develop`. The dry run builds, tests, and smoke-tests both packages. It creates no release.
7. Create an annotated tag and push it to `gitlab`:

   ```bash
   git tag -a v0.1.0 -m v0.1.0
   git push gitlab v0.1.0
   ```

   Create the tag on `develop`, because `main` has no pipeline. The tag must be `v` plus the version of `Cargo.toml`. A tag with a suffix makes a pre-release.
8. Wait for the pipeline of the tag. It runs the version check, the gate, both builds, and the publish job. The publish job creates the release.
9. Open the release page `https://gitlab.example.com/root/giraph/-/releases`. Check these points:
   - The release has five files: two archives, two `.sha256` files, and `SHA256SUMS`.
   - The PyPI registry of `root/giraph` (Deploy, Package registry) holds the package `giraph` with two wheels for this version.
   - The first line of the notes reads `built from <commit>`.
   - The commit in that line equals the commit of the tag. Run `git ls-remote gitlab "refs/tags/v0.1.0^{}"`.
   - The notes below the first line match the section of `CHANGELOG.md`.
10. Download `SHA256SUMS` and the archives. The project is private, so sign in to the release page in a browser, or send the header `PRIVATE-TOKEN` with `curl`. Then run `sha256sum -c --ignore-missing SHA256SUMS`.

## When a job fails

- Retry the failed job from the page of the GitLab pipeline. A test that fails once on a slow runner can pass on the second run. Find the cause when it fails twice.
- A retry of the publish job is safe when the tag is unchanged. The job uploads the files again. It creates the release only when no release exists. When a release exists for the same commit, the job ends with success and writes nothing.
- If the publish job says to delete the release and the tag, and to push the tag again, the tag points at another commit than the release. Delete the release on the GitLab release page. Delete the tag on the GitLab tag page, because GitLab refuses to delete a protected tag with `git push`. Then push the tag again.
- If a wheel upload fails with status 403, the person who pushed the tag has a role below Maintainer. The protection rule of setup step 12 refuses the upload. Let a Maintainer or Owner push the tag.
- If an upload fails with status 400, the registry does not allow duplicate package files. A re-run after a partial upload then fails at the first file. Allow duplicate generic package files in the package settings, or delete the package files of that version in the package registry. Then retry the job.
- A new pipeline for a tag whose wheels are uploaded fails at the wheel check. The new build makes new bytes, and the registry keeps the old wheels. The failed job writes nothing, so the generic files stay as they were.
  - If the release does not exist, delete that version of the PyPI package `giraph` in the package registry of `root/giraph`. Then run the publish job again.
  - If the release exists, the published release and its wheels are consistent. Do nothing. To publish the new pipeline instead, delete the release and the PyPI version. Then run the publish job again.
- If the publish job says that a wheel is missing after step 4b, a person deleted the version during the run. No release exists. Run the publish job again.
- A retry of the same publish job is safe. It uses the same artifacts, so it skips the wheels that the registry already holds.
- The wheel check also fails when the index holds another file of the version, for example a file that a person uploaded by hand. The message names the file. Delete that file, or the whole version, in the package registry.
- If the publish job says that `CHANGELOG.md` has no section for the version, add the section and commit it. Then delete the tag on the GitLab tag page. Then create the tag again at the new commit.
- If the macOS jobs stay pending, the Mac sleeps or the runner is down. Run `gitlab-runner status`. After one hour GitLab drops them. Then retry the dropped jobs in the pipeline of the tag. A new pipeline from the web page never publishes.
- If a job says that `third_party/grammars` is empty, check the job token allowlist of `root/giraph-grammars`. Then push the grammar commit to `gitlab`.

## Use a package

```bash
sha256sum -c --ignore-missing SHA256SUMS
tar -xzf giraph-<version>-<target>.tar.gz
```

Put the `giraph` binary on `PATH`.

On macOS, a browser adds a quarantine flag to the download. The package is not signed, so macOS blocks the binary. Remove the flag:

```bash
xattr -d com.apple.quarantine giraph
```

Downloads with `curl` have no flag. A private project needs a token: `curl -L --header "PRIVATE-TOKEN: <token>" -O <link of the file>`.
