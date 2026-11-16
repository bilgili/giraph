## 1. Design

- [ ] 1.1 Write `design.md`: the argument parse, the call path without a transport, the text format, and the exit status.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Command

- [ ] 2.1 Make the tool dispatch callable without a transport.
- [ ] 2.2 Add `giraph q <tool>` with `key=value` pairs and `--json`.
- [ ] 2.3 Add `--format json|text` and `--list`.
- [ ] 2.4 Add tests: the same result as the server, each exit status.

## 3. Docs

- [ ] 3.1 Add the command to `docs/cli.md` and `README.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `openspec validate add-cli-queries --strict`.
