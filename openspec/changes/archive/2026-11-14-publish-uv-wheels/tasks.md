## 1. Wheels
- [x] 1.1 Write `ci/scripts/wheel.py` for D2 to D5.
- [x] 1.2 Write `ci/scripts/test_wheel.py` for D10.
- [x] 1.3 Write `ci/scripts/smoke-wheel.sh` for D6.

## 2. Publication
- [x] 2.1 Add the wheel check to step 1, step 3, and the 409 re-read, and add the steps 3b and 4b of D7 to `ci/scripts/publish.sh`.
- [x] 2.2 Add the PyPI registry endpoints to `ci/scripts/fake_gitlab.py`.
- [x] 2.3 Add the cases of D10 to `ci/scripts/test-publish.sh`. Make `no_create` and `release_ok` match the releases path.

## 3. Pipeline
- [x] 3.1 Add the pinned uv download and the wheel steps to the build jobs of `.gitlab-ci.yml`. Add `dist-out/*.whl` to the artifacts.
- [x] 3.2 Make the version job run `wheel.py pep440`.
- [x] 3.3 Make the `scripts` job run `test_wheel.py`.
- [x] 3.4 Make `check-pins.sh` check the uv download line.

## 4. Documents
- [x] 4.1 Add the uv install to `README.md`.
- [x] 4.2 Add the wheels, the setup steps of D8, the failure of D7, and the pre-release rule of D3 to `docs/release.md`.
- [x] 4.3 Add an entry to `CHANGELOG.md` under `Unreleased`.

## 5. Check
- [x] 5.1 `shellcheck`, `check-pins.sh`, `test-publish.sh`, and `test_wheel.py` pass.
- [x] 5.2 `sany` and `tlc` pass on the model.
- [x] 5.3 A local `uv tool install` of a wheel from a release archive passes.
- [x] 5.4 The rehearsal on a scratch project passes with the job token: index read, upload, a wrong `sha256_digest`, and package protection rules. Delete the scratch project.
- [x] 5.5 `openspec validate publish-uv-wheels --strict` passes.
- [x] 5.6 Put the check of the PyPI name `giraph` (D8) into the procedure that updates `main` in `docs/release.md`. The owner registers the name before that update.
- [x] 5.7 PyPI request forwarding is off for the instance and for the namespace `root` (D8).
