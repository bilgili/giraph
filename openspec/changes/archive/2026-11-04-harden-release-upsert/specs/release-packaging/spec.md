## MODIFIED Requirements

### Requirement: Release publication
The release job SHALL run only for a push of a tag, only after every earlier job succeeded, and its condition SHALL NOT use a status function. It SHALL have write permission to repository contents, and no other job SHALL have it. Before any request to the GitHub API, the publication script SHALL check that the archive set is exactly the two expected archives and their checksum files, and that every checksum verifies. The script SHALL fail unless the commit of the remote tag equals the commit of the run. It SHALL list the releases and SHALL select those that belong to the tag: a published release by its tag name, and a draft by its tag name or its release name, because GitHub reports the tag name of a draft as `untagged-<hash>`. It SHALL create a draft when none exists, SHALL replace the assets of a draft when exactly one draft exists, and SHALL fail without any write when a published release exists, also when a draft of the same name exists next to it, or when more than one release exists. The reset of an existing draft SHALL set its tag name and its release name to the tag, so that the release a person publishes has the tag that the script checked. After the selection it SHALL address the release by its identifier and not by the tag name. It SHALL set the notes of the draft to `upload in progress` before it uploads the first file, and SHALL set them to `built from <commit>` in its last call, after every upload succeeded. It SHALL keep any text that a person wrote below the first line of the notes of an existing draft. Push runs for one tag SHALL NOT overlap, a pending push run SHALL NOT be cancelled by a manual run, and a running run SHALL NOT be cancelled by a later run. The gate that the release workflow reuses SHALL NOT share a concurrency group with any other run, and only the runs of one pull request SHALL share a group in the gate workflow. A manual run of the release workflow SHALL build and test every package and SHALL NOT create or change a release, also when started on a tag. The documentation SHALL tell the person who publishes a draft to publish it only when its notes name the commit of the tag, and SHALL name the repository setting for immutable releases as a step of the setup.

#### Scenario: One build fails
- **WHEN** the build for `aarch64-apple-darwin` fails
- **THEN** the release job does not run

#### Scenario: Dry run
- **WHEN** a person starts the release workflow by hand
- **THEN** the packages upload as workflow artifacts and no release exists afterwards

#### Scenario: Dry run on a tag ref
- **WHEN** a person starts the release workflow by hand and selects a tag as the ref
- **THEN** the release job does not run

#### Scenario: Moved tag
- **WHEN** a person deletes the tag during a run and pushes it again at another commit, and the first run reaches the release job
- **THEN** the release job fails before any write and attaches nothing

#### Scenario: Re-run of the release job
- **WHEN** a person re-runs the release job and a draft for the tag exists, and GitHub reports the tag name of that draft as `untagged-<hash>`
- **THEN** the draft keeps one set of assets and no second release appears
- **AND** the notes of the draft read `built from <commit>` when the job ends

#### Scenario: Published release exists
- **WHEN** a release for the tag is already published and a run reaches the release job
- **THEN** the release job fails and makes no write request

#### Scenario: Two releases for one tag
- **WHEN** the release list holds two releases with the tag name
- **THEN** the release job fails and makes no write request

#### Scenario: Notes of the person
- **WHEN** the existing draft has the notes `built from OLD`, an empty line, and `my notes`, and the release job runs again
- **THEN** the notes end as `built from <commit>`, an empty line, and `my notes`

#### Scenario: Upload fails
- **WHEN** the second upload fails
- **THEN** the notes of the draft still read `upload in progress`

#### Scenario: Unexpected file
- **WHEN** the download directory holds a file other than the two archives and their checksum files
- **THEN** the script fails before any request to the API

#### Scenario: Many releases
- **WHEN** the repository has more than 100 releases and none has the tag name
- **THEN** the script creates a draft

#### Scenario: Published release next to a draft
- **WHEN** a published release for the tag exists and a draft with the same release name exists next to it
- **THEN** the script fails with the message that the release is already published, and it makes no write request

#### Scenario: Draft with another tag name
- **WHEN** a draft has the release name of the tag but holds another tag name, and the job runs
- **THEN** the reset of the draft sets its tag name and its release name to the tag
