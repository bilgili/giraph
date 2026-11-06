# Release packages

This document describes how the self-hosted GitLab builds the giraph packages, how it drafts the GitHub release, and how to cut a release. The OpenSpec changes `add-release-packaging` and `gitlab-release-pipeline` hold the design.

The GitLab pipeline in `.gitlab-ci.yml` runs the version check, the gate, both builds with their smoke tests, and `publish.sh`. The GitHub workflow `release` runs only by hand, as a dry run. A tag push starts no GitHub run.

## Packages

| Package | Built on | Minimum system |
|---|---|---|
| `giraph-<version>-x86_64-unknown-linux-gnu.tar.gz` | Ubuntu 24.04 | glibc 2.39 (Ubuntu 24.04 or newer, Debian 13 or newer) |
| `giraph-<version>-aarch64-apple-darwin.tar.gz` | macOS 26 | macOS 14.0 on Apple silicon |

There is no Windows package. The code uses Unix-only interfaces. Windows users run the Linux package in WSL2 (Windows Subsystem for Linux).

Size: the binary has 173 MB on both systems, and each archive has 19 MB. The parse tables of the grammars take most of the space. Measured on the Linux binary: the highest glibc symbol is `GLIBC_2.39`, which equals the floor.

The package needs `git` 2.31 or newer on `PATH`. The package holds the binary `giraph`, the file `THIRD_PARTY_NOTICES`, and the file `THIRD_PARTY_LICENSES.md`. The second file lists the license of every Rust crate in the binary.

The package has the default features only. The features `embed`, `vector-postgres`, and `all-languages` need a build from source.

The file `.github/scripts/floors.sh` holds the two minimum versions. Change a minimum there. The smoke test fails when a binary does not match the file.

## One-time setup on GitHub

1. Put the grammar repository `giraph-grammars` under the same GitHub owner as this repository. The submodule URL in `.gitmodules` is relative (`../giraph-grammars`), so GitHub resolves it next to this repository.
2. If the grammar repository is private, create a fine-grained personal access token. Give it the permission `Contents: read` on both repositories. Set an expiry date. Save it as the repository secret `GRAMMARS_TOKEN`.
3. Keep the default workflow permission of the repository at read-only.
4. Turn on the setting "Enable release immutability" (Settings, General, Releases) before the first release. GitHub then rejects changes to the files of a published release and locks its tag. Without the setting, two races can leave a release that does not match its tag. The cost: a published release cannot be repaired. A bad release needs a new version.
5. Add a tag ruleset for the pattern `v*` (Settings, Rules, Rulesets). Let only the owners of the repository create and delete these tags. The publish job compares the draft with the tag on GitHub, so that tag must be trustworthy.

Steps 1 and 2 are for the GitHub `ci` workflow and the GitHub dry run. Pull requests from forks and from Dependabot get no repository secrets. Their jobs stop at the step "Check the grammar submodule" when the grammar repository is private.

## One-time setup on GitLab

GitLab is the Community Edition at `gitlab.example.com`. It has no pull mirror, so the local clone pushes to GitLab.

1. Create the private projects `root/giraph` and `root/giraph-grammars`.
2. Protect the tags `v*` in both projects (Settings, Repository, Protected tags). Let only maintainers create them.
3. In `root/giraph-grammars`, add `root/giraph` to the job token allowlist (Settings, CI/CD, Job token permissions). The submodule checkout of the pipeline uses the job token of `root/giraph`.
4. In `root/giraph`, set "Minimum role to use pipeline variables" to "No one allowed" (Settings, CI/CD, Variables). A pipeline variable can otherwise change the commit that `publish.sh` checks.
5. Add the remotes:

   ```bash
   git remote add gitlab https://gitlab.example.com/root/giraph.git
   git -C third_party/grammars remote add gitlab https://gitlab.example.com/root/giraph-grammars.git
   ```

6. Push `main` of both repositories to `gitlab`. Push the grammar commit before a giraph commit that uses it.
7. Install `gitlab-runner`, `rustup`, and `infisical` on the Mac with Homebrew. The Infisical CI include uses `apt-get` when `infisical` is missing, and that fails on macOS.
8. Register the Mac runner. It is a project runner of `root/giraph` with the `shell` executor, the tag `macos-arm64`, "Run untagged jobs" off, and "Protected" on. Set `concurrent = 1` in `~/.gitlab-runner/config.toml`. The Mac jobs put the rustup proxies first in `PATH` themselves, because the login shell puts the Homebrew Rust first. Run `gitlab-runner install` as your user. Then run `gitlab-runner start`. The runner then starts at login.
9. Create a fine-grained GitHub token with `Contents: read and write` on `bilgili/gitgraph` only. Set an expiry date. Write it into Infisical: selfhost project, folder `/gitgraph`, env `prod`, name `GITHUB_RELEASE_TOKEN`.
10. Create an Infisical machine identity for giraph only. Give it OIDC auth with the issuer `https://gitlab.example.com`, the audience `infisical.example.com`, and the bound claims `project_path` `root/giraph`, `ref_protected` `true`, and `ref_type` `tag`. Give it read access to `/gitgraph` only. Keep only `GITHUB_RELEASE_TOKEN` in that folder: a secret there can override a job variable.
11. In `root/giraph`, set the project variables `INFISICAL_MACHINE_IDENTITY_ID` and `INFISICAL_PROJECT_ID`. They are identifiers, not secrets.

The Mac runner runs every job as your user, so the build scripts and tests of every crate can read your files. Keep the Mac awake and the runner online during a release. GitLab drops a pending job after one hour when no runner of its tag is online.

## Cut a release

1. Set the new version in `[workspace.package]` of `Cargo.toml`. Run `cargo check` to update `Cargo.lock`. Commit both files to `main`.
2. Push `main` to `origin`, then to `gitlab`.
3. Run the dry run. In GitLab, open Build, Pipelines, and choose "Run pipeline" on `main`. The dry run builds, tests, and smoke-tests both packages. It creates no release.
4. Create an annotated tag. Push it to `origin` first. Then push it to `gitlab`. Then check that both remotes name the same commit.

   ```bash
   git tag -a v0.1.0 -m v0.1.0
   git push origin v0.1.0
   git push gitlab v0.1.0
   git ls-remote origin "refs/tags/v0.1.0^{}"
   git ls-remote gitlab "refs/tags/v0.1.0^{}"
   ```

   The tag must be `v` plus the version of `Cargo.toml`. A tag with a suffix (`v0.2.0-rc.1`) makes a pre-release.
5. Wait for the GitLab pipeline of the tag. It runs the version check, the gate, both builds, and the publish job. Do not push the tag again while it runs.
6. Open the draft release on GitHub. Check these points:
   - The release has five files: two archives, two `.sha256` files, and `SHA256SUMS`.
   - The first line of the notes reads `built from <commit>`. The text `upload in progress` means that a job has not finished or has failed. Do not publish then.
   - The commit in that line is the commit of the tag on GitHub. Use the `git ls-remote origin` command of step 4. Do not compare with the GitLab tag.
   - The commit is on `main`: `git branch -r --contains <commit>` lists `origin/main`.
   - The GitLab pipeline list shows no pipeline that is running or pending for this tag, and no publish job waits for the resource group `release`.
7. Add your release notes below the first line. Never change or delete the first line. The publish job keeps the text below it.
8. Press "Publish release".
9. Check the published files. Download `SHA256SUMS` and the archives. Then run `sha256sum -c --ignore-missing SHA256SUMS`.

## When a job fails

- Retry the failed job from the page of the GitLab pipeline. A test that fails once on a slow runner can pass on the second run. Find the cause when it fails twice. Retry a job of a tag only while the tag on GitHub still points at the commit of that pipeline.
- If the macOS jobs stay pending, the Mac sleeps or the runner is down. Run `gitlab-runner status`. After one hour GitLab drops them. Then retry the dropped jobs in the pipeline of the tag. A new pipeline from the web UI never publishes.
- If a job says that `third_party/grammars` is empty, check the job token allowlist of `root/giraph-grammars`. Then push the grammar commit to `gitlab`.
- If the publish job says that the tag points at another commit, the tag on GitHub differs from the tag on GitLab. The job changed nothing. Push the tag again in the order of step 4. GitLab refuses to delete a protected tag through `git push`, so delete it in the GitLab UI first.
- If the publish job says that the release is already published, the version was released before. Raise the version.
- If the publish job fails at its first GitHub call, the GitHub token can be expired. Renew it in Infisical.
- A retry of the publish job replaces the files of an existing draft and keeps your notes below the first line. The job finds the draft by its name, which is the tag. Do not rename the draft, or the next job creates a second draft. The job never changes a published release. A publish job that stops in the middle leaves the first line `upload in progress`, and the next job repairs the draft.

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

Downloads with `curl` have no flag.
