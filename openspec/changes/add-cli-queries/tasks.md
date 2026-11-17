## 1. Design

- [x] 1.1 Write `design.md`: the argument parse, the call path without a transport, the text format, and the exit status.
- [x] 1.2 Run the design review subagent. Model the deadline and the runtime end in TLA+ (`design.tla`). Fold its findings into `design.md`.

## 2. Command

- [x] 2.1 Make `serve::check_args` public. `Session::call` is the dispatch without a transport (design D1).
- [x] 2.2 Add `giraph q <tool>` with `key=value` pairs and `--json`. End the runtime with `shutdown_background`, also in `giraph mcp`.
- [x] 2.3 Add `--format json|text` and `--list`.
- [x] 2.4 Add tests: the same result as the server, each exit status, `no_match`, a closed pipe, and the deadline.

## 3. Docs

- [x] 3.1 Add the command to `docs/cli.md` and `README.md`. Name `GIRAPH_MCP_DEADLINE_SECS` and the rule "status 1 with `index busy`: run again".

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `openspec validate add-cli-queries --strict`.
