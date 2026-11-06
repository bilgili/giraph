## Why

giraph builds only from source today. A user must install Rust and clone the grammar submodule (635 MB) to get the `giraph` binary. The user wants GitHub Continuous Integration (CI) to build installable packages for Linux and macOS, and to gate every change with tests.

The user also asked for Windows. The code does not compile for Windows. `supervise`, `state`, `install`, `embed::queue`, `watch::daemon`, and `watch::probe` use Unix process groups, Unix sockets, user ID checks, and file modes without a Windows fallback. A Windows port is a feature of its own. This change builds Linux and macOS packages now and leaves Windows to a later change (design D1).

The repository is not on GitHub yet. This change adds the files that GitHub reads. It does not create a remote and does not push.

## What Changes

- Add the workflow `.github/workflows/ci.yml`. It checks formatting, runs `clippy` with warnings as errors, and runs the test suite on two native runners (Ubuntu x86_64 and macOS Apple silicon).
- Add the workflow `.github/workflows/release.yml`. A tag `vX.Y.Z` starts it. It reuses `ci.yml` as a gate, builds two packages, tests each package, and creates a draft GitHub release.
- Add scripts under `.github/scripts/`: `package.sh` (build, archive, checksum), `smoke.sh` (run the packaged binary), `floors.sh` (the minimum macOS and glibc versions), `publish.sh` (create or update the draft release), `test-publish.sh` (test `publish.sh` against a fake API server), and `check-pins.sh` (check the action pins).
- Add `rust-toolchain.toml`, which pins the compiler version for every developer and every CI job.
- Add `about.toml` and `about.hbs`. `cargo about` uses them to put the licenses of all dependencies into each package.
- Add the document `docs/release.md`. It describes how to cut a release, which secrets the workflows need, and the runtime requirements of the package.
- Add a TLA+ model of the publish protocol across workflow runs (`design.tla`), with one configuration for each guard.

## Capabilities

### New Capabilities

- `release-packaging`: the targets, the package contents and names, the version gate, the CI gate, the package smoke test, and the release publication rules.

### Modified Capabilities

None. No runtime behavior of `giraph` changes.

## Impact

- New files: two workflows, six scripts, `rust-toolchain.toml`, `about.toml`, `about.hbs`, `docs/release.md`.
- Changed file: workspace `Cargo.toml` (`rust-version`). `cargo build --release` does not change. `rust-toolchain.toml` makes `rustup` install Rust 1.99.1 for any developer who does not have it.
- New external needs, once the repository is on GitHub: a sibling repository `giraph-grammars` under the same owner (the submodule URL is relative), and the repository secret `GRAMMARS_TOKEN` when that repository is private.
- Out of scope: Windows packages, the `embed`, `vector-postgres`, and `all-languages` features in packages, code signing and notarization, package managers (Homebrew, apt), container images, and crates.io publication.
