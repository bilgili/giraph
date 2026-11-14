## 1. Design

- [ ] 1.1 Re-run the TLA+ model of `publish-uv-wheels` with three wheels, or record why no run is needed (design D4).
- [ ] 1.2 Fold the review findings into `design.md`.

## 2. Wheel

- [ ] 2.1 `wheel.py`: the Windows triple, `win_amd64`, and `giraph.exe` (design D1). Update `test_wheel.py`.
- [ ] 2.2 `smoke-wheel.sh`: the Windows branch with `uv pip install --target --python-platform` and Wine (design D2).

## 3. Pipeline and docs

- [ ] 3.1 `publish.sh` takes the triples from `wheel.py`. `test-publish.sh` expects three wheels (design D4).
- [ ] 3.2 `.gitlab-ci.yml`: the wheel steps in `build-windows`, `python3` in `.windows` (design D3).
- [ ] 3.3 `README.md`, `docs/release.md`, `CHANGELOG.md`: the uv install on Windows.

## 4. Verification

- [ ] 4.1 `shellcheck`, `check-pins.sh`, `test-publish.sh`, `test_wheel.py`, and `openspec validate add-windows-wheel --strict` pass.
- [ ] 4.2 A dry-run pipeline passes on GitLab.
- [ ] 4.3 The owner runs `uv tool install giraph --default-index giraph=<registry URL>` on a Windows machine, then `giraph --version`, before the first release with the Windows wheel.
