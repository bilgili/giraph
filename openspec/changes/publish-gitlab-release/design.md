## Context

The pipeline in `.gitlab-ci.yml` builds and tests two packages. A tag push then runs `publish.sh`. That script drafts a GitHub release with a token from Infisical. A person checks the draft and publishes it. GitHub keeps the release immutable after that. Those two safeguards (a person, and immutability) made the old guards enough.

A GitLab release is visible when it exists. Nothing makes it a draft. The new job publishes without a person. The safeguards must move into the script.

## Decisions

**D1. Host.** The release lives on GitLab. The packages live in the generic package registry of `root/giraph`. The release links them. Discarded: a GitHub release (needs a GitHub repository, a token, and Infisical). Discarded: job artifacts only (they expire).

**D2. One owner.** `ci/scripts/publish.sh` is the only code that writes to GitLab. The job only calls it. The script uses three endpoints of the API: the single tag, the releases, and the generic package files. It reads `CI_API_V4_URL`, `CI_PROJECT_ID`, `CI_JOB_TOKEN`, `CI_COMMIT_TAG`, `VERSION`, and `PRERELEASE`. It takes the distribution directory and the path of `CHANGELOG.md` as arguments. It takes the run commit from `git rev-parse HEAD`, never from `CI_COMMIT_SHA`. It has no variable that replaces the token header. Tests set `CI_JOB_TOKEN` and `CI_API_V4_URL`. The script passes the token to `curl` on standard input (`-K -`), never on the command line.

**D3. Order.** The script runs these steps in this order, and stops at the first failure.
1. Check the inputs without a network call (D4).
2. Read the tag. Its commit must equal the run commit.
3. Read the release of the tag (D5).
4. Upload the five files.
5. Read the tag again. Its commit must equal the run commit.
6. Create the release. The request has no `ref`.
7. Compare the commit in the answer with the run commit (D6).

The release is the last write. A failed upload leaves files and no release. A re-run uploads the files again. The registry serves the newest file of a name.

**D4. Checks without a network call.** `TAG` is `v` plus `VERSION`. The directory holds exactly the two archives and their checksum files. Every checksum verifies and names its own archive. The script builds `SHA256SUMS` in a temporary directory, never in the input directory. `CHANGELOG.md` has a section for the version. The heading starts with the literal text `## [VERSION]`. The section ends at the next line that starts with `## `. It keeps the `###` lines. It must hold at least one line. A tag with a suffix needs its own section, for example `## [1.0.0-rc.1]`.

**D5. Release exists.** The read has three outcomes. Status 404 means no release. Status 200 means a release: when its commit equals the run commit and the first line of its notes names the run commit, the script ends with success and writes nothing; otherwise it fails and writes nothing. Any other status fails. The script never treats an error as "no release". The script never updates or deletes a release.

**D6. Create.** The notes are `built from <commit>`, an empty line, and the section of `CHANGELOG.md`. The script builds the request body with `jq --arg`. The request has five links of the type `package`, one for each file. The tag name decides the commit, because GitLab ignores `ref` for an existing tag. When the answer holds another commit than the run commit, the script fails and tells the person to delete the release, and to delete and push the tag again. On status 409 the script runs the read of D5 once more and applies the same rule. A tag with a suffix gets the release name `<tag> (pre-release)`.

**D7. Why no stronger guard.** GitLab has no conditional create. A person can delete the tag and push it at another commit between step 5 and step 6. The model shows the result: a release with the new commit and the old notes. Step 7 turns that case into a failed job, so it is never a quiet success. Step 5 makes the window small. The old design accepted a smaller form of the same risk.

**D8. Runner and rule.** The publish job runs on the Linux image of the other Linux jobs. It needs `curl`, `jq`, and `sha256sum`. It keeps the resource group `release`. It runs only when the pipeline source is `push`, `CI_COMMIT_TAG` is set, and `CI_COMMIT_REF_PROTECTED` is `true`. A pipeline from the web or the API never publishes.

**D9. Trust boundary.** The job token of every job in a pipeline acts as the person who pushed the tag. It can call the releases API and the package API of this project. Every job that runs `cargo test` or a build script holds that token. A person with the right to push a protected tag already owns those scripts. The design accepts this risk. It replaces the old rule "only the publish job reads the token". A pipeline variable outranks a predefined variable, so a person could change `CI_API_V4_URL` and send the token to another host. The project setting "Minimum role to use pipeline variables" is "No one allowed". This setting is a requirement. The documentation names it as a setup step.

**D10. Removal.** The GitHub workflows, the GitHub publish script, its fake server, and the pin check go away. The Infisical include and its variables go away. `package.sh`, `smoke.sh`, and `floors.sh` move to `ci/scripts`.

**D11. Gate on `main`.** The GitHub workflow ran the gate for each push to `main`. Its removal ends that gate. The pipeline therefore also runs for a push to the default branch. The jobs are the same as in the dry run. The publish job does not run. The version job checks the tag only when `CI_COMMIT_TAG` is set.

**D12. Tests.** `test-publish.sh` starts `fake_gitlab.py` and runs the script against it. These cases must pass.
- First publication. The request holds five `package` links and no `ref`. The notes hold the real 1.0.0 section, which has quotes.
- Re-run on the same commit and the same first line: success, no write.
- Same commit, other first line: failure, no write.
- Other commit: failure, no write.
- Moved tag before the uploads, and between the uploads and the create.
- Create answer with another commit: failure with the delete message.
- Annotated tag: the tag object differs from the commit.
- Read of the release answers 403 or 500: failure, no write.
- Create answers 409.
- Re-run after a partial upload.
- Upload answers 400 for a duplicate.
- Wrong tag name, unexpected file, checksum mismatch, a checksum file that names another archive, missing changelog section.
- The input directory is unchanged. The token does not appear in the arguments of `curl`.
- Pre-release name.

The fake server holds our reading of GitLab. A rehearsal checks that reading on the real server before the release: a scratch project runs `publish.sh` in a pipeline with a throwaway tag. It shows the rights of the job token, the status 409, the commit in the answer, and the file that a download returns. The rehearsal project is deleted after the check.

## Risks

- The job token must have the right to write releases and package files. The rehearsal proves it.
- A person with the right to change releases can replace a file of a published release. The old design had immutable releases. The new design does not. D9 records this.
- A project that turns off duplicate package files makes a re-run fail at the upload. The script reports the status.

## TLA+

The model `design.tla` has a retag and a rogue-writer variant. The configuration `design-naive.cfg` shows the counter-example for the first design: a run passes the tag check, a person deletes the tag and pushes it at another commit, and the create then makes a release with the new commit, the old notes, and the old files, and the job is green. The configuration `design.cfg` checks the design of D3 to D7 and passes with 5,231 distinct states. Run:

```sh
sany openspec/changes/publish-gitlab-release/design.tla
tlc openspec/changes/publish-gitlab-release/design.tla -config openspec/changes/publish-gitlab-release/design.cfg
```
