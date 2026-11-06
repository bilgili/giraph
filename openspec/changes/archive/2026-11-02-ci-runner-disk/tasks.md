## 1. Workflow

- [x] 1.1 Add the step "Free disk space" as the first step of the `test` job in `ci.yml` (design D1).
- [x] 1.2 Add the step "Report disk use after the cache restore" right after the cache action (design D2).
- [x] 1.3 Add the step "Report disk use" as the last step of the `test` job, with `if: always()` (design D2).

## 2. Verify

- [x] 2.1 Run `actionlint .github/workflows/*.yml`, `.github/scripts/check-pins.sh` and `shellcheck -x .github/scripts/*.sh`.
- [x] 2.2 Run `openspec validate ci-runner-disk --strict`.
- [x] 2.3 Push `main` and check that `ci` passes on both runners. Record the free disk from the log. Run 41434864063 on `5f39670`: both runners passed. The Linux runner had 13 GB free before the step and 35 GB free after it.
