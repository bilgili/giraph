## Context

The release pipeline builds two archives, tests them with `smoke.sh`, and publishes them with `publish.sh` (change `publish-gitlab-release`). The project `root/giraph` (id 27) on `gitlab.example.com` is private. The GitLab instance is the Community Edition 19.5. Each project on it has a PyPI registry.

A probe on a scratch project on 2026-11-14 gave these facts about that registry. The scratch project is deleted.

- An upload is `POST /projects/:id/packages/pypi` with a multipart body. It answers 201.
- A second upload of the same file name answers 400 `Validation failed: File name has already been taken`. The digest of the second upload has no effect on this answer.
- `GET /projects/:id/packages/pypi/simple/giraph` answers 200 with one link for each file. Each link ends in `#sha256=<digest>`. The probe sent `sha256_digest`, and the link held that digest.
- A read without credentials answers 401. A personal access token works as the password of basic authentication.
- `uv tool install giraph --default-index giraph=<simple URL>` with `UV_INDEX_GIRAPH_USERNAME` and `UV_INDEX_GIRAPH_PASSWORD` installs the wheel. The tool receipt keeps the index URL and no credential. `uv tool upgrade giraph` then reads the same index. Without credentials the install fails with 401 and does not read public PyPI.
A rehearsal on a second scratch project on 2026-11-14 ran `publish.sh` in a tag pipeline with the job token. It gave these facts. The scratch project is deleted.

- The job token reads the index (404, then 200) and uploads wheels (201) with basic authentication. The first publication, and a green re-run through the wheel check of step 3, passed.
- GitLab does not check `sha256_digest`. The index serves the digest that the uploader sent, also `0000…`. An upload without the field gives the link `files/<name>#sha256=` with no digest.
- The index puts all links on one line.
- Package protection rules of the Community Edition 19.5 cover PyPI packages. A rule for `giraph` with the push level Maintainer was accepted.

- For a package that the project does not hold, the read answered 302 to `https://pypi.org/simple/giraph/`. This was the instance setting "Forward PyPI package requests". On 2026-11-14 the owner turned it off for the instance and for the namespace `root`, with `gitlab-rails`. The REST API of the Community Edition does not take this setting. The same read now answers 404.

## Goals and non-goals

- Goal: `uv tool install` installs the released binary on the two release targets.
- Goal: a later change can add public PyPI with no change to the wheel layout.
- Non-goal: a build from source through uv (`uv tool install git+...`). That needs a `pyproject.toml`, maturin, the Rust toolchain, and the private grammar submodule on the machine of the user.
- Non-goal: wheels for release 1.0.0. A retry of the 1.0.0 publish job runs the `publish.sh` of the 1.0.0 commit, which has no wheel step. A backfill would be a write outside `publish.sh`, so this change does not do it.

## Decisions

**D1. Channel.** The wheels go to the PyPI registry of `root/giraph`. The publish job uses the job token, as for the generic package files. The project keeps the rule "the job token is the only credential of the publish job". Discarded for now: public PyPI. It needs a PyPI token in a CI variable, which breaks that rule, and it makes the binary public. D9 keeps it possible.

**D2. The wheel wraps the archive.** `ci/scripts/wheel.py build <archive> <out-dir>` reads the archive and writes one wheel. The wheel holds the binary of the archive byte for byte, at `giraph-<version>.data/scripts/giraph` with the mode 0755. An installer copies that file to its `bin` directory. No Python code runs when a person runs `giraph`. The script uses the Python standard library only. Discarded: maturin with `bindings = "bin"`. It runs a second `cargo build`, so the wheel would hold a binary that `smoke.sh` did not test. It also skips the floor checks of `package.sh`, and it adds a `pyproject.toml` and a maturin pin.

**D3. Version.** A wheel version is a PEP 440 version. `wheel.py pep440` maps `X.Y.Z` to `X.Y.Z`, and `X.Y.Z-alpha.N`, `-beta.N`, `-rc.N` to `X.Y.ZaN`, `X.Y.ZbN`, `X.Y.ZrcN`. Every other suffix fails. `wheel.py` is the only owner of this map. The version job calls it, so a version without a PEP 440 form fails before any build. `build` takes the version from the archive name, and `publish.sh` gets the wheel names from `wheel.py name`. uv installs a pre-release only when the person asks for it, or when no final version exists. So the first release with wheels must be a final version.

**D4. Tags.** The Python tag is `py3` and the ABI tag is `none`, because the binary does not use Python. The platform tag comes from `floors.sh`, the one file with the floors: `manylinux_<GLIBC_MAX>_x86_64` and `macosx_<MACOS_MIN>_arm64`, with `_` for `.`. For the floors of today the wheel names are `giraph-<v>-py3-none-manylinux_2_39_x86_64.whl` and `giraph-<v>-py3-none-macosx_14_0_arm64.whl`. An installer refuses a wheel whose tag the host does not support. That is the same rule as the floors.

**D5. Wheel contents.** The wheel holds the binary, `METADATA`, `WHEEL`, `RECORD`, and the license files of the archive under `.dist-info/licenses/`. `METADATA` uses version 2.4 with `License-Expression: MIT` and one `License-File` line for each license file. `wheel.py` refuses an archive with an unexpected entry or with a missing or empty license file. Every zip entry has the time 1980-01-01 and a fixed order, so two builds from one archive give the same bytes.

**D6. Build job.** After `smoke.sh`, the job runs `wheel.py build` and then `smoke-wheel.sh <wheel> <archive>`.
- `smoke-wheel.sh` runs `uv tool install --offline --no-index --find-links <dir of the wheel> giraph==<pep440>`. So uv selects the wheel by its name and its tag, as it does from the registry.
- It uses empty directories for the tools, the binaries, the cache, and `HOME`. It sets `UV_NO_CONFIG=1` and clears every other `UV_` variable, because the Mac runner runs as a person.
- It checks that the installed `giraph --version` prints `giraph <version>`, and that the installed file has the same bytes as the binary of the archive.
- The offline install uses the Python of the host: `python3` of the Ubuntu image, or the Command Line Tools on the Mac.

The job adds `dist-out/*.whl` to its artifacts. `.gitlab-ci.yml` downloads one pinned uv for each triple and checks its SHA-256 digest with `sha256sum -c`. `check-pins.sh` checks that a `sha256sum -c` line follows each uv download line, and that each uv URL names a version.

**D7. Publish order.** `publish.sh` gets the steps 3b and 4b, and step 3 gets a wheel check. The other steps do not change.
1. Step 1 also requires exactly the two wheels of `wheel.py name` in the directory.
2. The index read gives a list of file names and digests. The status 404 gives an empty list. The status 302 also gives an empty list, and the script does not follow a redirect. The status 200 gives the links. Any other status fails.
3. The wheel check passes when no link of the version names a file other than the two wheels, and every link to a wheel has the digest of the run. A link of the version is a link whose name starts with `giraph-<pep440>-` or `giraph-<pep440>.`. The script reads no other link, because a link of another version can have any form. A link of the version without a digest matches no wheel. The match is a prefix of the file name, not the version equality of PEP 440. So the check does not see another spelling of the version, such as `giraph-1.2-` for `1.2.0` or a local version `1.2.0+x`.
4. Step 3: when a release exists for the run commit, the script reads the index. It ends green only when both wheels are in the list with the digests of the run and the wheel check passes. Otherwise it fails with no write. The re-read after a 409 applies the same rule.
5. Step 3b, before any upload: the script reads the index once and applies the wheel check. When the check fails, the script fails before any write. The message names the file and tells the person to delete that version of the PyPI package `giraph`.
6. Step 4 uploads the five generic files, as before.
7. Step 4b uploads each wheel that the list of step 3b does not hold. It sends `name`, `version`, `filetype`, `pyversion`, `metadata_version`, `sha256_digest`, and `md5_digest`. Only the status 201 passes.
8. Step 4c reads the index again after the uploads, and requires both wheels with the digests of the run and the wheel check. It closes the window in which a person deletes the version during the run, as step 5 does for the tag. A delete between step 4c and step 6 stays unseen, like a tag move between step 5 and step 6.
9. The authentication of 3, 3b, 4b, and 4c is basic authentication with the user `gitlab-ci-token` and the job token. The script gives both to `curl` on standard input, as for the token header.

The digest in the index is the claim of the uploader (Context). The check is still sound for a replaced file. A file that claims the digest of the run with other bytes fails the hash check of uv at install. A file that claims its true digest fails the wheel check.

The release is still the last write. So a green job means that the registry held both wheels of its run, with their digests, at the end of the job. A retry of the publish job uses the same artifacts, so it skips both wheels. A new pipeline for the same tag builds new binaries, and their bytes can differ. Its publish job then fails at step 3b until the person deletes the registry version. When the release exists, it fails at step 3. There the release and its wheels are consistent, so the message says that nothing changed. It tells the person to delete the release and the version only to publish the new pipeline instead. Step 3b comes before step 4, so a failed new pipeline does not replace the generic files.

**D8. Install and supply chain.** The documentation gives this command:

```bash
UV_INDEX_GIRAPH_USERNAME=<user> UV_INDEX_GIRAPH_PASSWORD=<token> \
  uv tool install giraph --default-index giraph=https://gitlab.example.com/api/v4/projects/27/packages/pypi/simple
```

- The token is a deploy token with the scope `read_package_registry`. A personal access token with the scope `read_api` also works, but it can read more.
- The option is `--default-index`, never `--index`. With `--index`, uv also reads public PyPI. uv moves on to the next index when an index answers 404. GitLab answers 404 for a missing version, and maybe for a token without access. The name `giraph` is free on public PyPI on 2026-11-14, so another person can register it.
- The documentation shows no bare `uvx giraph`. That form reads public PyPI. The form `uvx --default-index giraph=<URL> giraph mcp` is safe for the query server.
- `giraph install`, `init`, and `watch` write the canonical path of the running binary into the git hooks (`crates/giraph/src/main.rs`). Under `uvx` that path is in the uv cache, which `uv cache prune` deletes. So the documentation tells the person to run these commands only from a `uv tool install`.

These setup steps close the remaining paths. They are preconditions for the README text on `main`:
- PyPI request forwarding is off for the instance and for the namespace `root`. This is done (Context).
- The owner registers the name `giraph` on public PyPI.

**D9. Public PyPI later.** A later change adds a second target to the steps 3, 3b, and 4b. It uses the upload URL `https://upload.pypi.org/legacy/`, the simple index `https://pypi.org/simple/giraph/`, and a PyPI API token in a masked and protected CI variable. Trusted publishing of PyPI does not support a self-hosted GitLab. That change must handle these differences:
- PyPI answers 200 to an upload, not 201.
- PyPI serves the simple index from a cache. A retry can see "absent" and then get 400 `File already exists`. The script must treat that 400 as "read the index again".
- PyPI never accepts a file name again, also after a delete. So the recovery of D7 does not exist there. A new pipeline with other bytes needs a new version.
- `License-Expression` must name the licenses of the bundled crates, and the repository needs a `LICENSE` file for giraph itself.

The layout of the wheels stays: `METADATA` 2.4, the standard platform tags, and no local version.

**D10. Tests.** `ci/scripts/test_wheel.py` uses `unittest` and builds wheels from small synthetic archives. It checks the version map, the names, the tags from `floors.sh`, the zip entries and their modes, the hashes in `RECORD`, the same bytes for two builds, and the refusal of a bad archive. `fake_gitlab.py` gets the simple index and the upload of the PyPI registry, with the answers of the probe. `test-publish.sh` gets these cases:
- First publication: the index read, the five files, two wheel uploads, and then the create.
- Re-run with both wheels in the registry and the same digests: no wheel upload.
- A wheel in the registry with another digest: failure before any write.
- A foreign file of the version in the registry: failure before any write.
- The release exists for the run, and a wheel is missing: failure with no write.
- The simple index answers 302: the script does not follow the redirect and uploads.
- The simple index answers 500, or the upload answers 400: failure, no release.
- A missing wheel or an extra wheel in the directory: failure before any request.
- The job token does not appear in the arguments of `curl`.

The helpers `no_create` and `release_ok` match the path of the releases endpoint, because a wheel upload is also a POST. The `scripts` job runs `test_wheel.py`.

A rehearsal on a scratch project checks the reading of the fake server before the release. It shows that the job token can read the index (200 or 404) and can upload. It uploads once with a wrong `sha256_digest`, to show whether GitLab checks the field. `fake_gitlab.py` then does the same. It also shows whether package protection rules of the Community Edition 19.5 cover PyPI packages.

## Risks

- The job token must have the right to read and upload to the PyPI registry. The rehearsal proves it.
- A new pipeline for a tag that uploaded wheels fails until the person deletes the registry version (D7). The documentation gives the fix.
- The wheel check matches file names by prefix (D7). It does not see a file of the same version under another spelling.
- A job token of any pipeline of the project can upload a wheel of a higher version, or a wheel of the same version with a tag that uv prefers. uv then installs that wheel for every person, also on `uv tool upgrade`. For the generic files, a rogue writer can only replace files behind the release links. Here the rogue file wins the resolution. The wheel check of D7 detects a foreign file of the version of the run, during the run. It cannot see a later write or another version. This extends the trust boundary of D9 of `publish-gitlab-release`, and the project accepts it. Package protection rules cover PyPI (Context). A rule for `giraph` with the push level Maintainer limits uploads to jobs of a person with that role. This change does not set the rule. A later step sets it and checks that the publish job still uploads.
- A person who runs `uv tool install` with `--index` instead of `--default-index` can get a package from public PyPI. D8 reduces this risk. It does not remove it.
- The wheels are as large as the archives (about 19 MB each). The registry keeps each version.

## TLA+

`design.tla` extends the model of `publish-gitlab-release` with the steps 3, 3b, and 4b of D7. The model has these parts:
- The PyPI registry maps a file name to a bytes id, and it refuses a taken name.
- The index read has the outcomes "absent", "same digest", "other digest", and "error". The status 404 and the status 302 are both "absent", and the model never follows a redirect.
- An upload can be stored while its answer is lost.

New actors:
- A person deletes the PyPI version.
- A person retries a build job, which gives new bytes. In the worst case each new pipeline gives new bytes.
- A person retries a passed publish job.
- A rogue writer uploads a wheel with the name of the run, or with another name.

The switches `DigestCmp`, `SkipSame`, `WheelCheckAt3`, and `Recheck` turn the guards on and off. The model keeps the invariants of the earlier model. It adds these invariants:
- `WheelsOfRelease`: a release holds the wheels of its own build.
- `OkMeansWheels`: a green job means that the registry holds the wheels of its run with its digests.
- `NoSelfBlock`: a retry never fails on its own stored upload.
- `NoForeignWheel`: no foreign file exists beside a release.

The bounds are two commits, three runs, two attempts for each run, and five actions of a person. TLC gives these results:

| Configuration | Change | Result | Distinct states |
|---|---|---|---|
| `design.cfg` | The design of D7. | No error. | 25,949 |
| `design-delany.cfg` | The design, and a delete of the version at any idle time. | No error. | 26,445 |
| `design-nomanual.cfg` | The draft without the wheel check at step 3, and no manual create. | No error. | 22,461 |
| `design-asis.cfg` | The draft without the wheel check at step 3. | `OkMeansWheels` is violated. | 3,092 |
| `design-asis-delany.cfg` | The draft, and a delete of the version while a release exists. | `OkMeansWheels` is violated. | 7,619 |
| `design-nodigest.cfg` | The design without the digest comparison. | `WheelsOfRelease` is violated. | 21,418 |
| `design-noskip.cfg` | The design without the skip of a stored wheel. | `NoSelfBlock` is violated. | 8,420 |
| `design-norecheck.cfg` | The design without step 5. | `RetagOnlyInLastGap` is violated. | 2,613 |
| `design-naive.cfg` | The design without step 7. | `ReleaseConsistent` is violated. | 3,152 |
| `design-rogue.cfg` | The rogue writer of the generic files. | `BadIsFlagged` is violated. The project accepts this. | 1,256 |
| `design-rogue-pypi.cfg` | A rogue wheel with the name of the run. | No error. | 38,278 |
| `design-rogue-foreign.cfg` | A rogue wheel with another name, after the release. | `NoForeignWheel` is violated. The project accepts this (Risks). | 1,559 |

The model has no step 4c. The pre-merge review added it after the model check. It is a read with no write, so it cannot break an invariant of the table. It shrinks the window of a delete during the run, and `test-publish.sh` covers it. The model lets a person delete the version only while no job runs, so it does not show that window.

The state counts of a violated configuration change with the number of TLC workers. The violated invariant does not change.

The counter-examples:
- `design-asis.cfg`: the index read fails at step 4b. A person creates the release in the user interface. The retry ends green at step 3, and the registry holds no wheel. The wheel check at step 3 makes that retry fail.
- `design-asis-delany.cfg`: a job creates the release with its wheels. A person deletes the PyPI version and retries the passed job. It ends green at step 3 with no wheels.
- `design-nodigest.cfg`: the Linux wheel uploads, then step 4b fails. A person retries the build job, which gives new bytes, and then the publish job. The script skips the Linux wheel by its name alone. The release then comes from bytes that the registry does not hold.
- `design-noskip.cfg`: the registry stores the Linux wheel, but the answer is lost. The retry gets 400 for its own file.
- `design-rogue-foreign.cfg`: a release exists, and another job token uploads `giraph-99.0.0-py3-none-any.whl`. No step reads that name.

Run:

```sh
sany openspec/changes/publish-uv-wheels/design.tla
tlc openspec/changes/publish-uv-wheels/design.tla -config openspec/changes/publish-uv-wheels/design.cfg
```

Use the same command with each other `.cfg` file of the table.
