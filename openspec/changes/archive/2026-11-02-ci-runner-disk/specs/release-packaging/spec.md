## MODIFIED Requirements

### Requirement: Continuous integration gate
For each pull request and each push to `main`, a workflow SHALL check formatting with `cargo fmt --check`, run `cargo clippy` over all targets with warnings denied, and run `cargo test --workspace --no-fail-fast` on `ubuntu-24.04` and `macos-26`. The release workflow SHALL run this same workflow as a gate before any build, from one definition. Before the checkout, the test job on `ubuntu-24.04` SHALL delete the preinstalled toolsets that no step uses. Each test job SHALL print the free disk space and the size of `target` after the cache restore and after the tests, also when the tests fail. Every job SHALL set a timeout. The workflow SHALL NOT retry a failed test automatically.

#### Scenario: Clippy warning
- **WHEN** a pull request adds a `clippy` warning
- **THEN** the lint job fails

#### Scenario: Formatting
- **WHEN** a pull request adds an unformatted file
- **THEN** the format job fails

#### Scenario: Gate queued behind a manual run
- **WHEN** a manual run of the release workflow is in its gate and a push run of the same tag reaches its gate, and a second manual run starts
- **THEN** the gate of the push run is not cancelled

#### Scenario: Release needs the gate
- **WHEN** the test job fails on one runner during a release run
- **THEN** no package is built and no release is created

#### Scenario: Disk use in the log
- **WHEN** the test job fails on either runner
- **THEN** its log shows the free disk space and the size of `target` after the cache restore and after the tests
- **AND** on `ubuntu-24.04` its log also shows the free disk space before and after the deletion of the toolsets
