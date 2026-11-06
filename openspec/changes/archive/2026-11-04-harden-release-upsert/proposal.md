## Why

A review of the changes after the release `v0.1.0` found two defects in the code and four gaps in the tests.

- The reset of an existing draft in `publish.sh` does not set the tag name. A draft that has the release name of the tag but another tag name receives the assets. A person who publishes it publishes the wrong tag.
- A published release next to a draft of the same name gives the message "more than one release". The run is safe, but the message is wrong.
- `giraph --version` reads the current directory first. In a deleted directory it panics with status 101. A closed standard output also panics.
- The usage text lost a space (`index<path>`) and omits `-V`.
- The tests do not cover a published release that has the release name of the tag, a published release next to a draft, a draft on page 2, or the reset of the tag name.

## What Changes

- The reset of a draft sets `tag_name` and `name` to the tag.
- `publish.sh` fails with "already published" when any release for the tag is published.
- The version flag is handled before the current directory is read. It ignores a write error on standard output.
- The usage text is corrected and lists `-V`.
- Four new tests in `test-publish.sh` and one new test in `version.rs`.

## Impact

- Affected spec: `release-packaging` (Release publication), `code-graph-engine` (Version flag).
- Affected code: `.github/scripts/publish.sh`, `.github/scripts/test-publish.sh`, `crates/giraph/src/main.rs`, `crates/giraph/tests/version.rs`.
- No release is needed. The released packages do not change in behaviour that a user relies on.
