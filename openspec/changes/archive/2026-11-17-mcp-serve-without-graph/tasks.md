## 1. Session

- [x] 1.1 Add `serve::Session` with `tools()`, `call()`, and `close()` and the `OnceCell` of the server; make `protocol::run` take a `Session` (design D1).
- [x] 1.2 Parse the flags and the store URL in `src/main.rs` before the session; build a closed session for each error of `marker::open` (design D1).
- [x] 1.3 Make `serve::open(source, flag)` return an open session (design D1).
- [x] 1.4 Implement the open of `Session::call`: `get_or_try_init`, the detached task, the blocking pool for the synchronous parts, and the error text (design D2).
- [x] 1.5 Give the tool list of design D3 while closed, and pass no vector store to a late open.
- [x] 1.6 Write the log lines of design D4, and add the pause seam of the open under the feature `test-seams`.

## 2. Tests and documents

- [x] 2.1 Add the six tests of design D5 to `crates/giraph/tests/mcp.rs`, which holds the driver of the real binary.
- [x] 2.2 Update `docs/mcp-server.md` and the section "The MCP server" of `README.md`.

## 3. Verify

- [x] 3.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 3.2 Run `sany` and `tlc` on `design.tla` with `design.cfg` and `design-live.cfg`.
- [x] 3.3 Run `openspec validate mcp-serve-without-graph --strict`.

## 4. Review fixes

- [x] 4.1 Read pipelined responses in any order in `tests/mcp.rs` (`Mcp::responses`).
- [x] 4.2 Sleep the pause seam inside the blocking closure of the open, and bound the `ping` latency in its test (design D2 step 9).
- [x] 4.3 Replace `design.tla` with the model of the caller and the open task (design D2 step 7).
- [x] 4.4 Write the `opened` line from `Session` after the install, and ignore a failed write (design D2 step 8).
- [x] 4.5 Give the text `graph repository <path> did not open` when the marker is found (design D2 step 5).
- [x] 4.6 Run the slot list and the slot file removal of the SQLite store on the blocking pool (design D2 step 9).
- [x] 4.7 Document the exit status, the two error texts, and the argument check in the closed state.
- [x] 4.8 Add tests: a deadline during a late open, a closed standard error, a bad `GIRAPH_INDEX_URL`, and the `serving` line.

## 5. Review fixes (branch review)

- [x] 5.1 Send every log line of the server through `serve::log`, which ignores a failed write; no `eprintln!` stays in `serve/`.
- [x] 5.2 Add a test: a closed standard error and a `WORKING.jsonl` that is a directory; `graph_status` still answers.
