## Context

The server is read-only on the graph repository. The requirement "Read-only access to the graph repository" of `graph-query-server` says: "It SHALL write only to its index store." This change adds a second, local write target, so it modifies that requirement.

`state.rs` owns the state directory of a source worktree: `<git dir>/giraph/`, mode 0700. `state::dir(top)` creates the directory when it is missing and refuses a symbolic link, another owner, or a mode that others can open. `state::open` opens a file with `O_NOFOLLOW` and mode 0600. `state::log` appends one line with one `write_all` call. The state directory belongs to one source worktree, and git never tracks it.

`Server::call_once` resolves the view (`Base`, with `source_head`), applies the working overlay, and passes the tool to `tools::call`. `tools::call` reads the graph only. `get_node` returns a page of `{node, out, in}` items.

A node id is the hash of the node key: kind, file, QN (qualified name), and signature. A body change keeps the id. A rename, a move to another file, or a signature change gives a new id.

## Gate

Task 0.1 stays open. The proposal recommends deferral beside Hindsight and claude-mem. The user request of this run asks for "all proposals". The coordinator must confirm with the user that this change is still needed before the implementation starts. This design does not decide that question.

## Goals / Non-Goals

**Goals:**
- An agent records the outcome of a lead: `useful`, `dead_end`, or `corrected`.
- A later session sees the findings of a node next to the node.
- The graph repository, the index store, and the determinism of every graph answer stay as they are.
- Two servers can append at the same time, and no finding corrupts another.

**Non-Goals:**
- A lessons file made by an LLM (large language model).
- Shared findings across clones or across source worktrees.
- An edit or a delete of one finding. The user deletes the file.
- A link of a finding to a new node id after a rename.

## Decisions

### D1. Ownership and seams

| Behaviour | Owner | Seam |
|---|---|---|
| The file path, the line format, the append, the read | `findings.rs` (new) | `append(top, &Finding) -> io::Result<()>`, `read(top) -> io::Result<Vec<Finding>>` |
| The git dir without a create | `state.rs` | `state::git_dir(top)` splits out of `state::dir`; `dir` calls it |
| Argument checks, node checks, the stale rule, the `get_node` field | `serve/mod.rs` (`call_once`) | It handles `record_finding` and `findings` before `tools::call`, and adds the field after `get_node`. It never appends |
| The append, once, after the retry | `serve/mod.rs` (`Server::call`) | After the retry loop, it takes the `finding` of the result and calls `findings::append` on the blocking pool (D4) |
| Which transport may write | `serve/mod.rs` (`Server::tools`) | `Writes::Local` lists `record_finding`; `Writes::No` (the default) does not (D8) |
| Schemas and JSON shapes | `serve/tools.rs` | two `list()` rows, `finding_args`, `findings_json` |

`findings.rs` knows no graph and no MCP. The server owns the view, so the server checks the node ids and the stale rule against the overlay.

Discarded: the findings in the index store. The store is a cache that the server can drop and rebuild (a corrupt slot, a schema change). A finding is user data and must outlive a rebuild.

### D2. File location

The file is `<git dir>/giraph/findings.jsonl`, in the state directory of the source worktree of the server (`repo.source`). Thus the file has the protections of the state directory, and no file of the worktree content and no symbolic link can redirect the write. Each source worktree has its own file.

Discarded: `.git/giraph/findings.jsonl` of the graph repository, beside the index store. All worktrees would share it, but that directory has no owner and mode checks, and the index store directory is a cache.

`giraph push` sends refs only. The file is in no ref and in no graph worktree, so `push` never sends it.

### D3. Line format

Each line is one JSON (JavaScript Object Notation) object. `findings.rs` serializes a `#[derive(Serialize, Deserialize)] struct Finding` whose fields are in the key order of the table below. That order is the sorted order. Discarded: a `json!` map. Its key order changes when any dependency enables the `serde_json` feature `preserve_order`, and the lock file already has `indexmap` for `serde_json` through a build dependency.

```json
{"at":1794047889,"commit":"<source sha or null>","node_ids":["<id>"],"note":"<text>","outcome":"dead_end","question":"<text>","v":1}
```

| Key | Rule |
|---|---|
| `v` | 1. A reader skips a line with another value. |
| `at` | Unix seconds at the append. For information only; the order is the line order. |
| `commit` | `source_head` of the view, or null on an unborn branch. |
| `question` | The text of the client. |
| `node_ids` | 1 to 20 distinct node ids, in the order of the client. |
| `outcome` | `useful`, `dead_end`, or `corrected`. |
| `note` | Optional. Absent when the client gives none. |

One record, with its leading and its trailing newline (D4), is at most `MAX_LINE` (4,096) bytes. A longer finding is the tool error `finding too large: <n> bytes; the limit is 4096`. `serde_json` escapes each newline in a text, so a text cannot start a new line.

### D4. The append

`findings::append` does these steps:

1. Create the state directory with `state::dir` when it is missing.
2. Read the size of the file. When it is `MAX_FILE` (8 MiB) or more, return the error `findings.jsonl is full; delete it or move it`.
3. Open the file with `state::open` and append mode.
4. Write the record `"\n" + line + "\n"` with one `write` call. A short write is an error. The step never writes a second time, because a second call can come after a write of another server.

With append mode, the kernel puts each `write` at the end of the file. A local POSIX file system does not interleave two `write` calls on one file. On Windows, append mode opens the file with `FILE_APPEND_DATA`, and each `WriteFile` call writes at the end.

A short write (`ENOSPC`, `EDQUOT`, or `EFBIG`) leaves a prefix of a record with no trailing newline. Without the leading newline, the next whole line of any writer glues to that prefix and fails to parse, so a second finding is lost. The TLA+ model shows this (`design_as_written.cfg`). The leading newline ends the torn prefix before the next line, so the reader skips only the torn part. The reader skips empty parts, so the extra newlines cost nothing.

The append is at least once, not exactly once. The blocking append outlives a deadline or a cancel of the request. A short write that loses only the trailing newline still parses, after the leading newline of the next record (`design_torn_reply.cfg`). Thus `timed out`, `cancelled`, or a write error does not mean "no line", and a client retry can record the finding twice (`design_client_retry.cfg`). The tool text says: "after a timeout or an error, call findings before you record again". The tool adds no dedupe until a measurement shows duplicates.

The size check of step 2 and the write of step 4 are not atomic. Two servers can both pass the check, so the file can grow a few lines past `MAX_FILE`. The reader allows for this (D5).

The append is outside the retry by construction. `call_once` checks the arguments and the ids, builds the `Finding`, checks `MAX_LINE`, and returns `{"finding": …}` with the `view` block. It does not append. `Server::call` runs the retry loop. After the loop returns `Ok`, and only for `record_finding`, it deserializes the `finding` object as a `Finding` and appends it once on the blocking pool. An append error is the tool error of the call. Thus no store error, in `call_once` or in a later `on_view` closure, runs the append twice. Discarded: the append as the last step of `call_once`. add-multi-repo-graph D5 moves the CORRUPT retry into `on_view`, around the whole tool closure, and a later step in that closure then runs the append again (`design_post_append.cfg`).

Discarded: a lock file around the append. One write per line needs no lock, and a lock adds a stale-lock case.

### D5. The read

`findings::read` returns the findings in file order:

- No state directory or no file: an empty list, not an error. The read does not create the state directory.
- The read runs on the blocking pool, as the append does, for `findings` and for the `get_node` field.
- The read takes at most `MAX_FILE` + 1 MiB. The read splits at each newline. It skips an empty part and a last part without a newline.
- A line that does not parse, a line with `v` other than 1, and a line with a bad field are skipped.

`state::git_dir(top)` gives the path without a create. When `<git dir>/giraph` exists, the read checks it with `state::private_dir` and opens the file with `state::open`.

### D6. The tools

`record_finding` takes `question` (string), `node_ids` (array of ids), `outcome`, and optional `note`. In `call_once`:

1. Check the arguments: 1 to 20 distinct ids of 32 lowercase hex, and an `outcome` of the enum.
2. Read the ids through the overlay with one `nodes` read. An id that names no node of the view is the tool error `unknown node <id>`.
3. Build the `Finding` and check `MAX_LINE`.
4. Return `{"finding": <the finding as an object>}` with the `view` block. `Server::call` then appends it (D4).

`findings` takes optional `node` (an id) and `limit` (default 50, at most 500). In `call_once`:

1. Read the file on the blocking pool. A read error is a tool error.
2. Keep the findings that name `node`, or all findings. Reverse the order, so the newest comes first.
3. Keep `limit` findings. `truncated` is true when more exist.
4. Read the node ids of the page through the overlay with one `nodes` read. A finding with an id that the view does not have carries `stale: true`. `stale` is absent otherwise.
5. Return `{"items": [...], "truncated": bool}` with the `view` block.

Stale means "not in the view now". A later view that has the node again makes the finding not stale again. The rule reads the view, with the working overlay when it applies, so the spec text now says "the view".

### D7. The `get_node` field

After `tools::call` returns the `get_node` page, `call_once` reads the file once, on the blocking pool. For each item, it counts the findings that name the id of the node, per outcome. When the count is not zero, it adds `"findings": {"<outcome>": <count>}` to the item, with zero outcomes left out. A read error of the file does not fail `get_node`: the server logs it and adds no field.

The field makes `get_node` depend on a local file. The graph part of the answer stays a function of the view.

Discarded: the field on `search_nodes`, `callers`, and the other list tools. It adds a read to each call and bytes to each item. `get_node` is the call for one node.

### D8. Exception to the read-only rule

The server writes to two places: its index store and the findings file of `record_finding`. It writes nothing else. The spec delta modifies the requirement "Read-only access to the graph repository" to say this. The scenario "No graph writes" stays: `record_finding` changes no ref, no object, no note, and no file of a graph worktree.

The spec said "This file SHALL be the only file that the server writes". The index store is a second write target, so the spec now names both.

The write is local to the user. Thus only a transport of the local user may write. `Server` carries a `Writes` value, and `Server::tools` owns the rule:

- `Writes::No` is the default. `tools()` does not list `record_finding`, so `Server::call` rejects it as an unknown tool.
- `Writes::Local` lists `record_finding`. `giraph mcp` on standard input and output, and `giraph q`, pass `Writes::Local`.

add-http-mcp-transport keeps its rule "the server stays read-only", and its token has no scope. An HTTP session uses the default, so it lists `findings` only. A token holder cannot write into the git dir of the user. Discarded: the write over HTTP. It needs a threat model and a token scope that the HTTP design does not have. A later change can add both.

### D9. Determinism and fingerprint

The findings never enter a fold, a delta, the index store, or the engine. The engine fingerprint does not change. "Fold equals full index" stays true. Each answer of `findings` and the field of `get_node` depend on the local file. The other tools do not read it.

### D10. Errors

| Case | Result |
|---|---|
| a bad `outcome`, a bad id, 0 or more than 20 ids, a repeated id | tool error |
| an id that names no node of the view | tool error `unknown node <id>` |
| a line over 4,096 bytes | tool error `finding too large: …` |
| the file is 8 MiB or more | tool error `findings.jsonl is full; delete it or move it` |
| a state directory that is a symbolic link or has a bad owner or mode | tool error with the cause |
| no file, for `findings` | empty `items`, no error |
| a timeout, a cancel, or a write error after the append started | the error; the line can still exist (at least once, D4) |
| `record_finding` on a session with `Writes::No` (HTTP) | tool error `unknown tool record_finding` |

### D11. Test plan

- `findings.rs`: the line format, `MAX_LINE`, `MAX_FILE`, a torn last line, a line of `v` 2, and a missing state directory.
- Two appends at the same time: two threads append 1,000 lines each to one file. The read gives 2,000 findings, and each non-empty line parses.
- A torn record: a file with a record prefix and no trailing newline, then one whole append. The read gives the whole finding.
- The append outside the retry: a test seam fails the first `call_once` of `record_finding` with a CORRUPT error. The file gets one line.
- `Writes::No`: `tools()` has no `record_finding`, and a call is the error `unknown tool record_finding`.
- Two servers at the same time: two `giraph mcp` processes on one worktree each call `record_finding` 200 times. `findings` gives 400 items.
- `tests/serve.rs`: the scenarios "Record and read", "Stale finding", and "Deleted file", the `get_node` field, and the scenario "No graph writes" with `record_finding` in the call list.

## Composition

The change touches `call_once`, which `add-ranked-query` (the meaning seeds of `query`) also touches. Each change adds its own `match` arm by tool name, so the arms do not overlap. The change also touches `Server::call` (the append after the retry) and `Server::tools` (the `Writes` rule).

When add-multi-repo-graph lands, the `findings` and `record_finding` arms become `on_view` closures. The append stays in `Server::call`, after the retry of `on_view`. The change that lands second does the merge and records it in both designs. `giraph q record_finding …` and `giraph q findings` work with no extra code (`add-cli-queries`). The rule of `giraph q` names the findings file as its only write beside the index store.

## TLA+ model

`design.tla` models concurrent appends to `findings.jsonl` with torn writes, the CORRUPT retry, and client retries. `design.cfg` is the design of D4. The other configs are the discarded layouts and the limits of D4. The section "Review outcome" records the TLC results.

## Risks / Trade-offs

- [A network file system can interleave two appends] → The reader skips a torn part. The leading newline keeps the loss to the torn record.
- [Each `get_node` reads the file] → The read runs on the blocking pool. The file is small in normal use, and `MAX_FILE` bounds it. Add a cache keyed by the file length if a measurement shows a cost.
- [A client retry after a timeout records a finding twice] → The append is at least once (D4). The tool text tells the client to call `findings` first.
- [`giraph uninstall` can delete the state directory] → The file is user data. add-uninstall-command must name `findings.jsonl` and keep it, or delete it only behind a flag. The README section "Remove giraph" must name it.
- [A rename gives a new id, so the finding becomes stale] → `findings` shows it with `stale: true`. A link through `RENAMED_FROM` is a later change.
- [An agent records a wrong finding] → The user deletes the file. The finding never changes a graph answer.

## Review outcome

TLA+: `openspec/changes/add-work-memory/design.tla`. SANY: no errors. The model has a `Terminated` step, because an earlier run reported the terminal state as a deadlock. A torn write lands any proper prefix of a record.

- `design.cfg` (leading newline, append outside the retry): no error. 15,548 states generated, 8,235 distinct. `WholeWriteParses`, `AtMostOnce`, `SizeBound`, and `NoFalseFinding` hold. A rerun gave the same result.
- `design_as_written.cfg`: `WholeWriteParses` violated. A short write tears after its first byte group, and the next whole line of the same writer glues to it.
- `design_post_append.cfg`: `AtMostOnce` violated. A CORRUPT error after the append runs it again.
- `design_client_retry.cfg`: `AtMostOnce` violated. The deadline drops the request after the blocking append, and the client sends the finding again. D4 accepts this as "at least once".
- `design_torn_reply.cfg`: `ErrorMeansAbsent` violated. A short write that loses only the trailing newline parses, although the tool replied an error. D4 accepts this as "at least once".

| Finding | Severity | Outcome |
|---|---|---|
| A torn line costs more than one finding (TLC counterexample) | major | Fixed. D4 writes `"\n" + line + "\n"`. `MAX_LINE` counts both newlines. The scenario "Two servers append" says "each non-empty line parses". |
| The retry boundary moves with add-multi-repo-graph D5 (TLC counterexample) | major | Fixed. `call_once` never appends. `Server::call` appends once after the retry loop (D1, D4). |
| add-http-mcp-transport is read-only, and `record_finding` writes | major | Fixed. D8 adds `Writes`: the default lists no `record_finding`. Only stdio `giraph mcp` and `giraph q` pass `Writes::Local`. |
| The append is at least once (TLC counterexamples) | minor | Fixed by a statement. D4, D10, and the tool text say "at least once". No dedupe. |
| Sorted keys depend on no `preserve_order` | minor | Fixed. D3 serializes a struct with fields in the D3 order. |
| D6 and D7 do not say where the read runs | minor | Fixed. D5 runs the read on the blocking pool. The length cache stays in Risks. |
| Gate 0.1 is open | minor | Kept. The implementation starts only after the user confirms, and then with these fixes. |

Cross-change outcomes:

- add-http-mcp-transport: the owner of the write rule is `Server::tools` in this change (D8). The HTTP change keeps the default `Writes::No` and lists `findings` only. That change records the rule beside its token decision.
- add-multi-repo-graph D5: the append stays in `Server::call`, after the retry of `on_view`. The change that lands second does the merge. Merged by add-multi-repo-graph: `findings` and `record_finding` run in the `op` of `on_view`, and the append stays in `Server::call`.
- add-cli-queries: `giraph q` passes `Writes::Local`. Its exit rule covers the `items` page of `findings`.
- add-uninstall-command: it must name `<git dir>/giraph/findings.jsonl` and keep it, or delete it only behind a flag.
- add-http-mcp-transport `assets/tools.md`: if that change lands first, task 3.1 adds the lines of `findings` and `record_finding` there.
- Merge order: no change must merge before this change. Gate 0.1 blocks the implementation.


## Implementation notes

The implementation follows D1 to D11. These points differ from the text above or add to it:

- D4 step order: `findings::append` opens the file before the size check, and reads the size from the open file. Thus the check and the write use the same file, also when another process replaces the path. The behaviour is the same as steps 2 and 3.
- D8 seam: `Session::start` takes a `Writes` value, so the transport decides. `giraph mcp` passes `Writes::Local`. `serve::open` keeps the default `Writes::No`. The new `serve::open_writes` takes the value. `Server::tools` and a closed `Session::tools` both call one function, `listed(writes)`, which owns the rule.
- D8 and add-cli-queries: this base has no `giraph q`. The change that adds it must pass `Writes::Local`.
- D3: the `Finding` struct uses `serde` with the feature `derive`. The workspace now has `serde` as a direct dependency. The lock file already had `serde` and `serde_derive`.
- D11 seam: with the feature `test-seams`, the environment variable `GIRAPH_MCP_CORRUPT_FINDING` makes the first `record_finding` try of a server fail as a corrupt store. The seam fires at the end of `call_once`, after the `Finding` is built. The test also checks the log line of the rebuild.
- `findings` takes `limit` as the other tools do: 50 by default, clamped to 1 to 500.
- add-http-mcp-transport `assets/tools.md`: this base has no such file, so this change adds no line there. The change that creates the file adds the lines of `findings` and `record_finding`.
- The README section "Remove giraph" names `findings.jsonl` as an optional step.
- D3 `at`: `record_finding` sets `at` when it builds the `Finding` in `call_once`, before the retry and before the append. A CORRUPT retry builds the `Finding` again with a new `at`. Thus `at` is the build time of the successful try, not the time of the append. The value is for information only.
- D3 `commit`: the write path never writes `null`. A view needs a HEAD, so `record_finding` on an unborn branch fails earlier with the no-HEAD error. The reader still accepts `null`.

## Pre-merge review

| Finding | Severity | Outcome |
|---|---|---|
| `tests/embed.rs` calls `Server::open_flags` with 4 arguments, so the `embed` test suite does not compile. The CI jobs build no `embed` feature. | major | Fixed. The call passes `Writes::No`, because semantic search writes nothing (D8). Task 4.3 adds `cargo check -p giraph --tests --features embed`. A `ServerOptions` struct is discarded for now: the other in-flight changes edit the same signature, and a struct in this change makes each of them conflict. |
| `at` is the build time of the successful try, not the time of the append. `commit` is never null on the write path. | minor | Fixed by a statement in "Implementation notes". The value is for information only, so the code does not change. |
| No test covers the late open with `Writes::Local`, the D7 read error of `get_node`, or the D10 bad state directory. | minor | Fixed. `tests/mcp.rs` `late_open_keeps_local_writes` starts `giraph mcp` before `giraph init` and records a finding. A mutation to `Writes::default()` in `open_late` makes it fail. `tests/serve.rs` `bad_state_directory_is_a_findings_error` checks a symbolic link and mode 0755. |
| `two_servers_append_at_the_same_time` parses each line as any JSON value. | minor | Fixed. The test parses each line as `Finding`, checks `v` 1 and the node id, and checks 400 non-empty lines. |
