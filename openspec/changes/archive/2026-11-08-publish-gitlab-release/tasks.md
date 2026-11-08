## 1. Scripts
- [x] 1.1 Move `package.sh`, `smoke.sh`, and `floors.sh` to `ci/scripts`. Fix the paths inside them and in the documents.
- [x] 1.2 Write the new `ci/scripts/publish.sh` for D2 to D7.
- [x] 1.3 Write `ci/scripts/fake_gitlab.py` and `ci/scripts/test-publish.sh` for D12.
- [x] 1.4 Delete `.github/workflows`, `.github/scripts/publish.sh`, `fake_github.py`, and `check-pins.sh`.

## 2. Pipeline
- [x] 2.1 Rewrite the publish job of `.gitlab-ci.yml` for D8. Remove the Infisical include. Point the script paths at `ci/scripts`.
- [x] 2.2 Add the rule for a push to the default branch (D11). Make the version job check the tag only when `CI_COMMIT_TAG` is set.
- [x] 2.3 Update the comments at the top of `.gitlab-ci.yml`.

## 3. Documents
- [x] 3.1 Rewrite `docs/release.md` for GitLab only.
- [x] 3.2 Write the spec delta for `release-packaging`.

## 4. Check
- [x] 4.1 `shellcheck` and `test-publish.sh` pass.
- [x] 4.2 `sany` and `tlc` pass on the model.
- [x] 4.3 The rehearsal on a scratch project passes. Delete the scratch project.
- [x] 4.4 A pipeline on `main` builds and tests everything and publishes nothing.
- [x] 4.5 `openspec validate publish-gitlab-release` passes.
