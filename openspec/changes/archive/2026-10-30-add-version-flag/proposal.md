## Why

The command `giraph --version` prints the usage text and exits with status 2. A user cannot learn the version of an installed binary. The first release `v0.1.0` showed this. A bug report cannot name the version without the user running `giraph index`.

## What Changes

- The binary accepts `--version` and `-V` as the only argument. It prints `giraph <version>` on one line to standard output and exits with status 0.
- The usage text lists the flag.
- The package smoke test runs `giraph --version` on the extracted binary and compares the output with the version in the archive name.
- The workspace version rises to `0.2.0`. The release `v0.2.0` carries the flag.

## Impact

- Affected spec: `code-graph-engine` (new requirement), `release-packaging` (smoke test).
- Affected code: `crates/giraph/src/main.rs`, `.github/scripts/smoke.sh`, the version in `Cargo.toml` and `Cargo.lock`.
- Documentation: `README.md` (commands table).
