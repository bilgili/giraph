## 1. Design

- [ ] 1.1 Write `design.md`: the file of each platform, the marker rule, the JSON key rule, and the nudge hook.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Command

- [ ] 2.1 Add the marker editor and the JSON key editor with idempotence tests.
- [ ] 2.2 Add the platforms `claude`, `codex`, `cursor`, and `agents`.
- [ ] 2.3 Write the skill text in `crates/giraph/assets/SKILL.md`.
- [ ] 2.4 Add `giraph agent install` and `giraph agent uninstall`.
- [ ] 2.5 Add the `--nudge` hook with the limit of 3 reminders per session.
- [ ] 2.6 Add tests: second run changes no byte, uninstall restores the file, user content outside the markers stays.

## 3. Docs

- [ ] 3.1 Add the command to `README.md` and `docs/cli.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `openspec validate add-agent-install --strict`.
