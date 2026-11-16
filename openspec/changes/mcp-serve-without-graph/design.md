## Context

`main.rs` runs the `mcp` command in three steps: `repo::marker::open(cwd)` finds the source worktree and its graph repository, `serve::Server::open_flags` reads the store URL and opens the index store, and `serve::protocol::run` reads requests until standard input closes. When the first step gives no repository or an error, the command returns an error and the process exits before the client sends `initialize`.

`marker::open`, the read of the git config URL, and the host name read are synchronous: each runs git child processes with `Command::output()`. Today they run before the server starts. The MCP library (`rmcp`) spawns one task for each request on a current-thread runtime, so two tool calls can be in flight at the same time, and a synchronous call on that thread stops `ping`, the line framer, and the deadline timer.

`serve/semantic.rs` already loads its model one time behind a `tokio::sync::OnceCell` in a detached task (`Tool::loaded`).

The tool list is static, except for `semantic_search`, which the server lists only with the feature `embed` and a vector store URL. `open_flags` parses `--store` and `GIRAPH_INDEX_URL`; it needs a repository.

## Goals / Non-Goals

**Goals:**
- An agent that calls a tool in a repository with no graph gets a text that says what to do.
- A `giraph init` during the session makes the tools work with no restart of the client.
- One owner of the state: the `serve` module. `protocol.rs` keeps its role and passes tool calls in.
- `ping` and the deadline of a tool call work while the server opens.

**Non-Goals:**
- A tool that runs `giraph init`. The server stays read-only.
- A way back from the open state. A graph repository that goes away gives the read errors of today.
- A `tools/list_changed` notification.

## Decisions

### D1. `serve` owns a session with two states

`serve` gets a type `Session` with the methods `tools()`, `call()`, and `close()`. `protocol::run` takes a `Session` in place of a `Server` and changes in nothing else. A `Session` holds the start arguments (the working directory, the parsed store URL) and a `tokio::sync::OnceCell<Arc<Server>>`:

- Closed: the cell is empty.
- Open: the cell holds the server of today.

`main.rs` parses the options. `Session::start` checks the store URL (`--store` or `GIRAPH_INDEX_URL`) and, with the feature `embed`, the vector URL before it reads the marker, because `serve` owns the read of the environment variable. A bad flag or URL ends the process, as today. A bad model setting only turns `semantic_search` off, as today. Every error of `marker::open` gives a closed session: no repository, a directory that is not a git worktree, and a marker that git refuses. `serve::open(source, flag)`, which the tests use, builds a session that is open from the start.

Discarded: the state in `protocol.rs`. The module comment of `protocol.rs` says that it passes tool calls in, and the state would have two owners. Also discarded: a separate reason for "not a git worktree". That case is a git error whose text depends on the locale; the session gives the text of the error as it is.

### D2. The tool call path

`Session::call` does this for each `tools/call`:

1. If the cell holds a server, the tool runs on it.
2. Else the session calls `get_or_try_init` on the cell. The cell runs at most one open at a time. A call that waited reads the cell again when the wait ends, so it never starts a second open after a successful one.
3. The open runs as a detached task. Its synchronous parts (`marker::open`, the config read, the host name) run on the blocking pool. A deadline or a cancel of the tool call that started the open does not stop it.
4. The cell gets a server only after the open succeeds. A failed open leaves the cell empty, and the next tool call tries again.
5. When the open fails, the answer is a result with `isError` true and the text `no graph repository for <cwd>: run "giraph init" there, then call the tool again (<error text>)`.
6. The cell is not locked while a tool runs.

The session never leaves the open state.

A tool call that arrives while `giraph init` runs can find the marker before the first graph commit exists. The open then succeeds, and the tool gives the `no graph` error of today. A later call succeeds. So the open state is correct from the first successful open.

### D3. The tool list

`Session::tools()` gives the tools that need no vector store while the session is closed. A late open passes no vector store to the server, so `semantic_search` is not listed and not callable until the client starts the server again. `docs/mcp-server.md` says so.

`Session::close()` closes the store of the server when the cell holds one, and does nothing else.

### D4. Log lines

The server writes one line to standard error at the start: `giraph mcp: serving <source worktree>` or `giraph mcp: no graph repository for <cwd>; tools return an error until "giraph init"`. It writes `giraph mcp: opened <graph repository>` one time for each successful open.

### D5. Tests

`crates/giraph/tests/serve.rs`:

- A start in an empty directory: `initialize` and `tools/list` succeed, `graph_status` gives the tool error with the directory, and the process still runs.
- A start in a git worktree with no graph repository, then `giraph init`, then `graph_status`: the second call succeeds.
- Two `tools/call` lines sent one after the other with no wait, after `giraph init`, with the open paused by a seam of the feature `test-seams`: both succeed, and standard error has exactly one `opened` line.
- A `ping` during the paused open gets its answer.
- An open that fails one time and then succeeds: the first call gives the error, the second call succeeds.
- A bad `--store` URL in a directory with no graph repository ends the process at the start.

## TLA+ model

`design.tla` and `design.cfg` model D2: the cell, a marker that an outside process can create at any step, three concurrent tool calls, one open that can fail, and one call that can be aborted. The design review wrote the model and ran TLC: 22,678 states, 6,794 distinct states, depth 30.

- Invariants that hold: `TypeOK`, `AtMostOneStore`, `OpenOnce`, `NoToolInClosed`, `NoMarkerNoOpen`.
- Temporal properties that hold, with weak fairness on the server steps and strong fairness on the lock: `NeverBackToClosed` and `LaterCallsRun`.
- `LaterCallsRun` needs the assumption that an open succeeds after a finite number of failures.

The first draft of this design said only that "one lock guards the check and the open". The model of that weaker text (the state is not read again after the lock) violates `AtMostOneStore` at depth 13: the second call waits, the first call opens and releases the lock, and the second call opens again. Steps 2 and 4 of D2 are the result.

## Risks / Trade-offs

- [A process stays alive in each repository with no graph] → It holds no store and no file handle of the graph. It ends when standard input closes.
- [Each tool call in the closed state runs git] → The calls run on the blocking pool, and an agent stops after the first error text.
- [A client hides tool errors as well] → The text is the result content of the tool call, which each MCP client gives to the model.
- [`semantic_search` is missing after a late `giraph init`] → The document says so. A restart of the client lists it.
