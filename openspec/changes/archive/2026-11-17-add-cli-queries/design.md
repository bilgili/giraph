## Context

`main.rs` owns the command line. It parses `argv` by hand. Only `giraph mcp` builds an async runtime (a current-thread `tokio` runtime). A usage error exits with status 2, and another error exits with status 1.

`serve/mod.rs` owns the tool dispatch. `Session::call(name, args)` is the entry of the MCP protocol layer (`serve/protocol.rs`). It opens the server late when the directory got a graph repository after the start. `Server::call` checks the tool name and the argument names (`check_args`), runs `commit_changes` and `history` apart, and runs every other tool through `call_once`: the view, the slot advance, the working overlay, the tool, the `view` block, and `tools::cap`. The protocol layer adds one limit: the deadline of `GIRAPH_MCP_DEADLINE_SECS` (`protocol::deadline_from_env`, 60 seconds by default).

Thus the dispatch has no transport in it now. `Session::call` takes a name and a JSON (JavaScript Object Notation) object and returns a JSON value or a `ToolError`. The proposal named `Server::call_once`. That function skips the argument check and the "run apart" tools, so the command uses `Session::call`.

The server writes to its index store: the slot advance stores the fold of the view, and the open prunes old slots. The store is a cache of the graph repository. The proposal said that the command opens the store read-only "as the server does". That is not the rule of the server, so the spec now says what the command writes.

## Goals / Non-Goals

**Goals:**
- A shell, a script, or a CI (continuous integration) job runs any tool of the server and gets the same JSON as an MCP client.
- No tool logic, no schema, and no argument rule in the command layer.
- An exit status that a script can test.

**Non-Goals:**
- One command per tool with its own flags.
- A long-running process or a cache across calls.
- A text format for every tool.

## Decisions

### D1. Ownership and seams

| Behaviour | Owner | Seam |
|---|---|---|
| `argv` parse, value parse, exit status, output | `main.rs` (`fn q`) | calls `Session::start`, `Session::tools`, `serve::check_args`, `Session::call` |
| Tool dispatch, view, overlay, limits | `serve/mod.rs` | no change; `check_args` becomes `pub` |
| Text lines of the four list tools | `serve/text.rs` (new) | `text::lines(tool: &str, result: &Value) -> Option<Vec<String>>` |
| Deadline | `serve/protocol.rs` | `deadline_from_env()`, the same value as `giraph mcp` |

The data flow is one line: `argv` → `Map<String, Value>` → `Session::call` → `Value` → standard output.

Discarded: a `clap` parser with one subcommand per tool. That copies the tool schemas into the command layer, and each new tool then needs a command change.

### D2. Command line

```text
giraph q <tool> [<key>=<value>]... [--json <object>] [--format json|text]
giraph q --list
```

The parse rules:

1. The first word after `q` is the tool name, or `--list`.
2. `--json <object>` gives the whole argument object. Its value must parse as a JSON object.
3. `--format` takes `json` or `text`.
4. Each other word must have the form `<key>=<value>`. The key is the text before the first `=`.
5. A key that comes twice is a usage error.
6. `--json` together with a `key=value` pair is a usage error. Two sources for one object hide a mistake.

The spec said "the arguments come from `--json` when it is present, and else from the pairs". Rule 6 makes the mix an error, and the spec now says so.

### D3. Value parse

The command reads the input schema of the tool from `Session::tools()`. For a `key=value` pair:

- When the schema property of `key` has `"type": "string"`, or an `enum` of strings only, the value is a JSON string, unchanged.
- Otherwise, a value that parses as JSON is that JSON value, and any other value is a JSON string.

Thus `id=12345678901234567890123456789012` stays a string, and `include_unproven=true`, `depth=2`, and `kinds='["CALLS"]'` get their JSON types. A key that is not in the schema keeps the plain rule. `check_args` then rejects it.

The spec said "a value that parses as JSON is that JSON value". That rule turns a node id of decimal digits, and a `query=123`, into a number, and the tool then rejects it. The schema rule fixes this without tool logic in the command.

### D4. The call

`fn q` does these steps:

1. Parse the command line (D2). A parse error exits with status 2.
2. Build a current-thread runtime, as `giraph mcp` does.
3. Start the session with `Session::start(cwd, None, None, None)`. The store URL and the vector URL come from the environment and the git config, as for `giraph mcp` without flags. A bad URL exits with status 1.
4. Find the tool in `Session::tools()`. An unknown tool prints `usage: unknown tool <name>; tools: <names>` to standard error, and exits with status 2. Every usage error starts with `usage: `. The session closes on every path after the start: `fn q` runs the steps 4 to 7 in `q_run`, then closes the store once.
5. Check the argument names with `serve::check_args`. A bad name exits with status 2 and prints the error of `check_args`.
6. Call `Session::call` under `tokio::time::timeout(deadline_from_env())`. A tool error prints `giraph q: <error>` to standard error, and the exit status is 1. A timeout prints `giraph q: timed out`, and the exit status is 1. In both cases, the command goes to step 8.
7. Print the result (D5) and compute the exit status (D6).
8. Close the session (`Session::close`) under a timeout of 1 second, so the SQLite pool closes.
9. Call `rt.shutdown_background()`, and then return the exit status.

The deadline starts at the tool call (step 6), as for `giraph mcp`. Steps 3 to 5 have no deadline. They run git children, the store connect, and `prune_slots`, as the start of `giraph mcp` does. Discarded: one timeout over steps 3 to 6. Some of that work is blocking work that a timeout cannot end, so the bound would be false.

Step 9 bounds the command. `tokio::time::timeout` drops the call future, but a `spawn_blocking` task runs on: a reset fold in `advance::fold_of`, or the closure of `commit_changes` or `branch_impact`. The `Drop` of a `tokio` runtime waits for each blocking task with no limit. Thus without step 9, `giraph q` exits only when the fold ends, and a CI job can hang far past the deadline. `shutdown_background` does not wait. That is safe: a slot change commits in one store transaction, and SQLite rolls back an abandoned transaction. The TLA+ model (`design.tla`) checks this.

`giraph mcp` has the same wait when standard input closes. This change adds the same `shutdown_background` call to the end of `giraph mcp`. Thus both commands end by one rule.

A directory with no graph repository gives a closed session. The call then gives the tool error of the late open, which names `giraph init`. The command exits with status 1.

The server log lines (for example `giraph mcp: serving <path>`) go to standard error, as for `giraph mcp`. Discarded: a quiet flag in `serve::log`. It would also hide the store fallback message, which a user needs.

### D5. Output

`--format json` prints the result as one line of compact JSON (`serde_json::to_string`), then a newline. The command writes with `writeln!` to a locked standard output and treats `BrokenPipe` as success, so `giraph q … | head -1` does not panic. Rust ignores `SIGPIPE`, so `println!` panics there and exits with status 101. This is the value that `CallToolResult::structured` sends to an MCP client, so the scenario "Same result as the server" compares parsed JSON. `json` is the default when standard output is not a terminal (`std::io::IsTerminal`), and `text` otherwise.

`--format text` prints lines for `search_nodes`, `callers`, `callees`, and `impact`, and JSON for every other tool. `text::lines` reads the result shape only:

- A result with `groups` (the shape `brief`): one line per hit, `<file>:<line>\t<name>`, and the extra value of the hit as a third column when present.
- A result with `items`: one line per item. The node is `item.node` when present, else the item. The columns are tab-separated: `<file>:<line>` (or `<file>` with no line), the kind, the name (the QN when present, else `name`, else `to_name`), `depth=<d>` or `count=<n>` when present, and the id when present. For a hit with an edge, the kind column is the edge kind.
- The `view` block is not printed. When `truncated` is true, the command prints `giraph q: truncated` to standard error.

Thus `text.rs` copies no tool rule. A new shape of these four tools needs a change of `text.rs` only.

### D6. Exit status

| Status | Case |
|---|---|
| 3 | "no match": a top-level `items`, `groups`, or `nodes` list is empty, the top-level `names` list is empty or absent, and the top-level `truncated` is not true; or a top-level `found` is false |
| 0 | every other result; `--list` |
| 1 | a tool error, a timeout, a startup error |
| 2 | a usage error: D2 rules, an unknown tool, an unknown argument name |

The function `no_match(result: &Value) -> bool` in `main.rs` holds this rule. It is the one rule for every result shape of the group:

| Tool | Shape | Status 3 when |
|---|---|---|
| `search_nodes`, `callers`, `callees`, `impact`, `findings` | `items` or `groups` (and `names` of `callees` in the `brief` shape) | the list is empty and `names` is empty or absent |
| `query` | `nodes` (and `seeds`) | `nodes` is empty |
| `path` | `found` | `found` is false |
| `commit_changes`, `branch_impact`, `history` | nested pages only | never |
| a multi-repo result (add-multi-repo-graph) | a `repos` map | never |

`tools::cap` can cut a list to empty and set `truncated` true. Such a result had matches, so it exits with status 0.

The status comes from the result and not from the format. Thus `--format json` and `--format text` exit with the same status.

The server gives a tool error for an unknown argument name. On the command line, that name is a usage mistake, so the command checks it first with the same function (`check_args`) and exits with status 2.

### D7. `--list`

`giraph q --list` prints one line per tool of `Session::tools()`, in list order: the name, a tab, and the arguments. The required arguments come first, in the order of `required`. The optional arguments follow in brackets, by name. Example: `callers\t[cross_language] [file] [id] …`. The command needs no graph repository for `--list`.

### D8. Write rule

The command writes where the server writes, and nowhere else: the slot of its index store (a cache) and, for `record_finding`, the findings file of `add-work-memory`. It never writes to the graph repository. add-work-memory owns the write rule (`Writes`, its D8). With that change, `fn q` starts the session with `Writes::Local`, as stdio `giraph mcp` does. The change that lands second adds the argument. A `giraph q` call beside a running `giraph mcp` on one store is two clients of one slot. The store already handles that case, as for two MCP servers: a busy store gives the tool error `index busy; retry`. The command then exits with status 1. `docs/cli.md` says: "status 1 with `index busy`: run the command again". A separate status comes only if a user asks for it.

### D9. Determinism and fingerprint

The command adds no graph logic, so each result is the result of the server at the same view. The engine fingerprint does not change. No persisted format changes.

### D10. Test plan

Integration tests in `crates/giraph/tests/cli_q.rs`, with the binary:

- The scenario "Same result as the server": `giraph q search_nodes query=parse --format json` equals the `structured` result of an MCP call at the same view.
- Each exit status: 0 (a match), 3 (the scenario "No match"), 1 (an unknown node id), 2 (the scenario "Unknown tool", a pair without `=`, a repeated key, `--json` with a pair, an unknown argument).
- `no_match` unit tests: an empty `nodes` list, `found` false, an empty list with `truncated` true (status 0), and a result with nested pages only (status 0). With `path` in the build, `giraph q path` with no path exits with status 3.
- A closed pipe: `giraph q search_nodes query=parse | head -c 1` exits with status 0.
- The deadline: with `GIRAPH_MCP_DEADLINE_SECS=1` and the test seam `GIRAPH_MCP_PAUSE_MS` in a blocking task, the command exits within 3 seconds.
- The value rule: an id of 32 decimal digits stays a string; `depth=2` is a number.
- `--format text` for `callers` in the shapes `full` and `brief`, and for `callees` in the shape `brief` with name-only targets (one `\t<name>` line per name).
- `giraph mcp` with the same seam and a closed input exits within 5 seconds.
- `--list` outside a graph repository.
- A directory with no graph repository: status 1, and the error names `giraph init`.

## Composition

The command runs every tool of the group with no extra code: `query`, `branch_impact`, `path`, `record_finding`, and `findings`. `--list` reads their schemas. Order: this change has no code dependency on the other four. Its tests use only the tools of `main`.

## TLA+ model

`design.tla` models one `giraph q` call with a blocking fold task, beside `giraph mcp` on the same slot. `design.cfg` is the design of D4. `design_as_written.cfg` is the discarded layout with the runtime `Drop` at the end of `fn q`. The section "Review outcome" records the TLC results.

## Risks / Trade-offs

- [Each call opens the store and folds when the slot is behind] → A script with many calls pays the open each time. `giraph mcp` stays the tool for many calls.
- [The value rule reads the schema, so a schema change can change a parse] → The rule follows the schema, which is the contract of the tool.
- [The log lines say `giraph mcp:`] → They go to standard error. A script reads standard output.

## Review outcome

TLA+: `openspec/changes/add-cli-queries/design.tla`. SANY: no errors. The model has a `Terminated` stutter step, because an earlier run reported the terminal state as a deadlock.

- `design.cfg` (`shutdown_background` after the call): no error. 256 states generated, 149 distinct. `TypeOK`, `SlotConsistent`, `OwnView`, and `ExitsAfterDeadline` hold, with `giraph mcp` on the same slot. A rerun gave the same result.
- `design_as_written.cfg` (the runtime `Drop` at the end of `fn q`): `ExitsAfterDeadline` violated. `q` times out, prints, and closes, then stays in the runtime `Drop` while its blocking fold runs.

| Finding | Severity | Outcome |
|---|---|---|
| The deadline does not bound the command (TLC counterexample) | major | Fixed. D4 step 9 calls `shutdown_background`, and `giraph mcp` gets the same call. D10 adds a test. |
| Context names `GIRAPH_DEADLINE_SECS` | minor | Fixed. Context names `GIRAPH_MCP_DEADLINE_SECS`. Task 3.1 uses that name in `docs/cli.md`. |
| The deadline does not cover `Session::start` | minor | Fixed by a statement. D4 says that the deadline starts at the tool call, as for `giraph mcp`. One timeout over blocking start work gives a false bound. |
| The exit status rule does not cover `nodes`, `found`, or a cut-to-empty list | minor | Fixed. D6 defines `no_match` once for every result shape of the group. The spec delta follows. D10 adds tests. |
| `println!` panics on a closed pipe | minor | Fixed. D5 writes with `writeln!` and treats `BrokenPipe` as success. |
| `index busy; retry` exits with status 1 | minor | Accepted. D8 and `docs/cli.md` say "run again". No new status until a user asks. |

Cross-change outcomes:

- The exit status rule covers `query` (add-ranked-query), `path` (add-shortest-path-tool), `findings` (add-work-memory), and the `repos` map of add-multi-repo-graph (D6).
- add-branch-impact-tool adds a stop flag to `branch_impact`. Step 9 does not depend on it: `shutdown_background` bounds the command for every blocking task.
- `record_finding` (add-work-memory) runs through `giraph q` on the stdio rule of that change. `giraph q` has no transport, so the HTTP rule does not apply.
- Merge order: no change must merge before this change. Its tests use only the tools of `main`. The `path` exit test runs when add-shortest-path-tool is in the build.


## Deviations

- The test `only_the_mcp_command_builds_a_runtime` (task 6.8 of add-mcp-query-server) guards that one command builds a runtime. `giraph q` builds a second runtime by D4 step 2. The test is now `only_the_mcp_commands_build_a_runtime`: it requires exactly one builder in `fn mcp` and one in `fn q`.
- `giraph q --list` reads `serve::tools::list()` and does not start a session. The list of an open session adds `semantic_search` when the build has the feature `embed` and a vector store is open. A call of `giraph q` has no `--vectors` option, so the tool list is the same in practice.
- An unknown tool is found after `Session::start`, so the `giraph mcp:` log lines can come before the `usage: ` line on standard error.
- No `assets/tools.md` exists in this base and this change adds no tool, so it adds no line there.

## Pre-merge review

| Finding | Severity | Outcome |
|---|---|---|
| The deadline test does not cover D4 step 9 (the async pause leaves no blocking task) | major | Fixed. The seam `GIRAPH_MCP_BLOCK_MS` sleeps in a `spawn_blocking` task on the call path. `deadline_bounds_the_command` uses it, and `mcp.rs` has the same test for `giraph mcp`. |
| `brief` `callees` with only name targets exits 3 and `--format text` drops the names | major | Fixed in the owners. `no_match` treats a non-empty `names` list as a match, `text::lines` prints `\t<name>`. D6 and the spec delta follow. Unit and integration tests added. |
| The test "Digit id stays a string" is vacuous | minor | Fixed. The test asserts that `must be a string` does not appear. |
| Usage exits after `Session::start` skip `session.close()` | minor | Fixed. `q_run` returns the status, and `fn q` closes the session once after it. |
| D4 step 4 names a different message than the code | minor | Fixed. D4 step 4 follows the code. |
| `closed_pipe_is_success` never reaches `q_print` and has dead code | minor | Fixed. The test runs a match and a no-match tool call on a closed pipe. Dead line removed. |
| Text format has no integration cover; a node-less hit prints no identifier | minor | Fixed. Integration tests for `callers` in both shapes. `item_line` falls back to `from` or `to`. |
| A repeated `--format` is accepted | minor | Fixed. It is a usage error, like `--json`. |
