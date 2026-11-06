## MODIFIED Requirements

### Requirement: Package smoke test
Before a package can enter a release, a job SHALL extract the archive into a new directory and SHALL run the extracted binary on a throw-away git repository. The git configuration of that run SHALL NOT read the user or system configuration. The repository SHALL hold one Python, one C++, and one Ruby file, each with one free function. `giraph index` SHALL print exactly one node of the label `Function` for each file, and a header line that names the engine `giraph <version>` with the version of the package. The extracted binary SHALL print `giraph <version>` for `--version`, with the version in the name of the archive. The test SHALL also check that the license files are not empty, that the Linux binary needs only the system libraries `libc`, `libm`, `libgcc_s`, `libstdc++`, `libdl`, `libpthread`, `librt`, and the dynamic loader, and that the macOS binary needs only libraries under `/usr/lib/` and `/System/`. The job SHALL upload the archive only after this test passes.

#### Scenario: Plugin missing from the binary
- **WHEN** a build leaves the C++ plugin out of the registry and `giraph index` prints no `Function` node for the C++ file
- **THEN** the smoke test fails and the release job does not run

#### Scenario: Wrong version in the archive name
- **WHEN** the engine in the header differs from the version in the archive name
- **THEN** the smoke test fails

#### Scenario: Wrong version from the flag
- **WHEN** `giraph --version` of the extracted binary prints another version than the one in the archive name
- **THEN** the smoke test fails
