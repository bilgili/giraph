## 1. Design

- [x] 1.1 Write `design.md`: the file of each platform, the marker rule, the JSON key rule, and the nudge hook.
- [x] 1.2 Run the design review subagent. Record the TLA+ check of the marker editor (design D12). Fold its findings into `design.md`.

## 2. Command

- [x] 2.1 Add the marker editor and the JSON key editor with idempotence tests.
- [x] 2.2 Add the platforms `claude`, `codex`, `cursor`, and `agents`.
- [x] 2.3 Write the skill text: the frontmatter constant and `crates/giraph/assets/tools.md` (shared with `add-http-mcp-transport` D7). Check the Codex paths of design U1.
- [x] 2.4 Add `giraph agent install` and `giraph agent uninstall`.
- [x] 2.5 Add the `--nudge` hook with the limit of 3 reminders per session.
- [x] 2.6 Add tests: second run changes no byte, uninstall restores the file, user content outside the markers stays, a user line after the block stays a separate line.
- [x] 2.7 Add the `claude mcp add` path for `claude` user scope and the read after the rename of client files (design D6).
- [ ] 2.8 Check by hand the working directory of a user-scope server in Cursor and Codex (design U3).

## 3. Docs

- [x] 3.1 Add the command to `README.md` and `docs/cli.md`. Name the `PATH` rule, the working-directory rule, the shared targets of `codex` and `agents`, and the rule to close the client before `--nudge`.

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `openspec validate add-agent-install --strict`.
