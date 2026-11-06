## MODIFIED Requirements

### Requirement: Version flag
The binary SHALL accept `--version` and `-V` as its only argument. It SHALL print `giraph <version>` on one line to standard output and exit with status 0. The line SHALL equal the `engine` name that the delta header holds. The command SHALL NOT open a repository and SHALL NOT read the current directory, so it works outside a git repository and in a deleted directory. Any other argument together with the flag SHALL be a usage error with status 2.

#### Scenario: Version outside a repository
- **WHEN** a user runs `giraph --version` in a directory that is not a git repository
- **THEN** the output is `giraph <version>` with the package version, and the status is 0

#### Scenario: Short flag
- **WHEN** a user runs `giraph -V`
- **THEN** the output and status equal those of `giraph --version`

#### Scenario: Flag with another argument
- **WHEN** a user runs `giraph --version index`
- **THEN** the command prints the usage text and exits with status 2

#### Scenario: Deleted working directory
- **WHEN** a user runs `giraph --version` in a directory that another process removed
- **THEN** the output is `giraph <version>` and the status is 0
