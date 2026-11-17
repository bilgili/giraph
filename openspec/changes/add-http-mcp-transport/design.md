## Context

`giraph mcp` serves one source worktree on standard input and output. The chain is: `main.rs::mcp` parses the options, `serve::Session::start` opens the session, and `serve::protocol::run` serves the `rmcp` handler `Mcp` through the line framer `serve::frame`. `Mcp` holds one `Arc<Session>`. `Session` holds the server in a `tokio::sync::OnceCell`, so a late `giraph init` opens it (mcp-serve-without-graph D1).

Facts from the source that this design uses:

- `rmcp` 3.8 has the feature `transport-streamable-http-server`. It gives `StreamableHttpService`, a `tower` service. The service does the Streamable HTTP (Hypertext Transfer Protocol) protocol, the `Host` check, the `Origin` check, and a body limit. It has no listener. `StreamableHttpServerConfig` is `#[non_exhaustive]`, so giraph sets it through its builder methods, not a struct literal.
- `rmcp` 3.8 serves the protocol version `2026-07-28` statelessly (SEP-2567). For older versions, its default is a stateful mode with MCP sessions and a standalone GET event stream.
- `hyper` 1.x and `hyper-util` 0.1.x are already in `Cargo.lock` as dev dependencies. `axum` is in `Cargo.lock` only through `testcontainers`.
- `blake3` is a dependency. `blake3::Hash` compares in constant time.
- The SQLite index store names a slot file `<dir>/<worktree>.sqlite` (`store/sqlite.rs`). The slot of a main worktree is `main` in every project.
- `serve::Server::prune_slots` drops slots of other worktrees in the same store directory.
- `serve::Session::start` calls `repo::marker::open` on the async thread. That call runs git child processes. `open_late` already runs the same call in `spawn_blocking`.
- `main.rs::mcp` builds the one current-thread runtime after it parses the options.
- `semantic::Tool` loads one embedding model for each server.

## Goals / Non-Goals

**Goals:**

- The same tools and the same result bytes over HTTP and over standard input and output.
- One owner for each concern: the transport owns the socket and the token, the registry owns the projects, and the session owns the view.
- No access to the graph without the token, on any bind.

**Non-Goals:**

- TLS (Transport Layer Security) in giraph. A reverse proxy does it (D3).
- A token scope for each project (D4).
- Write tools over HTTP. An HTTP session lists no tool that writes (D4).
- `--project` on standard input and output. That transport does not change.
- `semantic_search` with more than one project (D6).

## Decisions

### D1. Module layout and seams

```
main.rs::mcp ──options──▶ serve::http::serve(addr, token, hosts, registry)  (new, --http)
             └─────────▶ serve::protocol::run(registry, stdin, stdout)      (stdio, as today)

serve::http      socket, accept loop, timers, path, token  ──http::Request──▶ rmcp StreamableHttpService
serve::protocol  rmcp ServerHandler `Mcp`                  ──name, args────▶ serve::registry::Registry
serve::registry  project names, LRU of 8 entries, Weaks    ──name, args────▶ serve::Session
```

| Module | Owns | Does not own |
|---|---|---|
| `serve::http` (new) | The listener, the token check, the allowed hosts, the path `/mcp`, the connection limit, the connection timers, the shutdown. | MCP messages, projects. |
| `serve::protocol` | The `rmcp` handler: `tools/list`, `tools/call`, `resources/list`, `resources/read`, the deadline, the cancel. | Transport bytes, project lookup. |
| `serve::registry` (new) | The project names, the `project` argument, the view cache of at most 8 entries, the evicted entries that are still live, the resources. | The view rule, the store. |
| `serve::Session` | The view rule, the store, the late open, the `Writes` value of add-work-memory D8. One change: `Session::start` runs `marker::open` on the blocking pool (D5). | Names of projects. |

`Mcp` holds an `Arc<Registry>` in place of an `Arc<Session>`. For standard input and output, `Registry::single(session)` wraps the one session and adds no `project` argument. Thus `protocol.rs` has one code path for both transports.

The proposal puts the registry in `serve/mod.rs`. This design puts it in `serve/registry.rs`, because `serve/mod.rs` has 627 lines and the registry has its own state. Discarded: the registry inside `serve::http`. Then the protocol handler would know the transport.

### D2. The HTTP stack

`Cargo.toml` changes:

- `rmcp`: add the feature `transport-streamable-http-server`.
- Add `hyper` (features `server`, `http1`) and `hyper-util` (features `tokio`, `service`). Use the versions that `Cargo.lock` already holds, so `--locked` passes with no new crate download except the `rmcp` feature crates (`sse-stream`, `http-body-util`).

`serve::http::serve` runs on the current-thread runtime of today. The tools run their git work on the blocking pool, so one thread is enough. The accept loop does this for each connection:

1. Take a permit of a semaphore of 64. A connection over the limit waits in the kernel backlog.
2. Serve HTTP/1.1 with `http1::Builder::new().timer(TokioTimer::new()).header_read_timeout(10 s)`. A peer that sends no complete request head in 10 s loses the connection.
3. hyper starts the header read timeout again at each wait for a next request head. Thus the 10 s timeout is also the idle limit of a keep-alive connection. `serve::http` has no other connection timer.
4. For each request, run the gate (D3), then pass the request to `StreamableHttpService`.

The `StreamableHttpServerConfig` is `StreamableHttpServerConfig::default()` with these builder calls:

| Call | Reason |
|---|---|
| `.enforce_origin_validation()` with no allowed origin | A request from a browser page (with `Origin`) gets status 403. |
| `.with_max_request_body_bytes(1 << 20)` | The line limit of standard input. |
| `.with_allowed_hosts(..)` or `.disable_allowed_hosts()` | The host rule of D3. |
| The stateless mode with JSON responses, for every protocol version | No MCP session and no standalone GET stream. Thus no stream holds a permit for a long time, and the server needs no session count limit. |

The stateless mode is one mode for all versions, and `rmcp` already uses it for `2026-07-28`. A tool call is one POST and one JSON response. giraph sends no request and no notification to the client, so it loses nothing without the event stream. Over HTTP, a cancel is the close of the request: hyper drops the service future, and that drops the call. This is the `Finish` action of the model (D9). A `notifications/cancelled` in a second POST cannot name a request of another POST in the stateless mode, so the server accepts it and ignores it. Slice 1 checks the builder names of the stateless mode against `rmcp` 3.8. Discarded: the stateful mode. It needs a count limit for MCP sessions, and its GET streams hold permits.

On Ctrl+C or SIGTERM, the server stops the accept loop and sends a stop to each connection. Each connection calls the hyper `graceful_shutdown`, so an open request finishes. The server waits for the open requests at most one tool deadline, and then calls `Registry::close`. An open task can end after `Registry::close`. Its session then has no owner, and the process exit drops it. The index store is a cache, so this loses nothing.

Discarded: `axum`. It adds a router that one path does not need. Discarded: `tiny_http`. It is synchronous and has no event stream, so giraph would have to write the Streamable HTTP protocol. Discarded: an HTTP parser written for giraph. A parser at a trust boundary is a security risk.

### D3. The gate, the token rule, and the host rule

The gate runs before the body is read:

1. The path is not `/mcp`: status 404.
2. `Authorization` is not `Bearer <token>`: status 401 with `WWW-Authenticate: Bearer`. The body is empty.
3. Else the request goes to `rmcp`.

Each 401, 403, and 404 response has `Connection: close`. The gate sets the header on its own answers and on a 403 answer from `rmcp`.

The token comes from the first source that is set:

1. `--token-file <path>`: the file content, without trailing whitespace.
2. `GIRAPH_MCP_TOKEN`.

Every `--http` start needs a token. With no token, the command exits with status 1 and this text: `refusing to serve http without a token: set --token-file or GIRAPH_MCP_TOKEN`. Reason: the usual setup puts a TLS proxy on a public address in front of a loopback bind. A loopback bind is then no proof of a local client. A token on every start also closes the row "other local users" of D4.

`main.rs::mcp` removes `GIRAPH_MCP_TOKEN` from the process environment before it builds the runtime. Then no git child process inherits the token. `std::env::remove_var` is `unsafe` in edition 2024; the call is sound, because no other thread runs yet.

The server never reads a token from git config or `.giraph.toml`, because those are repository content or shared config. An empty token or a token shorter than 16 bytes stops the start with status 1. On Unix, a token file that the group or others can read gives a warning line. The server stores only `blake3::hash(token)`. It compares `blake3::hash(presented) == stored`; `blake3::Hash` equality is constant time, and the hash hides the length.

The address rule: `--http <addr>` needs a value, parsed as `SocketAddr`. There is no default address. A host name is a usage error (status 2), so no DNS (Domain Name System) lookup decides the bind. On a bind that is not loopback, the server writes a warning that it serves plain HTTP and that a TLS proxy must be in front.

The host rule: `--allowed-host <name>` is repeatable, only with `--http`. The `Host` check of `rmcp` then allows `localhost`, `127.0.0.1`, `::1`, and each `--allowed-host`. Without `--allowed-host`, a loopback bind allows the three loopback names, and a bind that is not loopback disables the check. A proxy that forwards a public `Host` needs `--allowed-host <public name>`; it does not need to rewrite `Host`. `docs/mcp-server.md` shows one proxy configuration.

Logs: one start line `giraph mcp: serving http://<addr>/mcp (projects: <names>)`. The server logs no request header and no request line. A connection error logs its kind only.

**Open question resolved: TLS.** giraph has no TLS. Use a reverse proxy. Reason: a TLS stack (`rustls`) adds certificate files, reload, and a larger dependency tree. A proxy does this better.

**Open question resolved: token scope per project.** No scope. An HTTP session lists no write tool (D4), and one token reads every registered project. To give a client fewer projects, run a second server with fewer `--project` options.

`--token-file`, `--allowed-host`, and `--project` without `--http` are usage errors (status 2). `main.rs::mcp` parses `--http` with the other options as a pair, because it always takes a value. Each usage error text starts with `usage: `. The first change that lands of this change and `add-graph-exports` adds the `usage: ` rule of `add-graph-exports` D6 to `main.rs`.

### D4. Threat model

| Boundary | Crosses it | Trust | Control |
|---|---|---|---|
| Network to listener | TCP connections | None | Token on every start, connection limit of 64, header read timeout of 10 s (also the idle limit), `Connection: close` on 401, 403, and 404, body limit of 1 MiB, token before body read. |
| Proxy to listener | Forwarded requests with a public `Host` | The operator | The token. `--allowed-host` names the public host. |
| Browser on the same host to loopback | Requests from web pages | None | The token, the `Origin` check (403), the `Host` check (DNS rebinding), no CORS (Cross-Origin Resource Sharing) headers. |
| Other local users to loopback | Requests | None | The token. |
| Client to registry | `project` argument | Untrusted text | A name lookup only. The server never reads a path that a client sends. |
| Client to tools | Tool arguments | Untrusted | The current `check_args` and limits. No change. |
| Client to the findings file | `record_finding` (add-work-memory) | Untrusted | An HTTP session uses `Writes::No` (add-work-memory D8). `Server::tools` does not list `record_finding`, and `Server::call` refuses it as an unknown tool. |
| Server to logs | Start line, errors | Logs are readable | No token, no `Authorization` header. |
| Process to token file | Token bytes | The operator | Read once at start. Warning on loose file mode. |
| Process to git children | Environment | The operator | `GIRAPH_MCP_TOKEN` is removed before the runtime starts. |

Threats that stay: an authenticated client can use CPU through many calls in parallel. Each call has the deadline. A peer without the token can open 64 connections every 10 s and delay other clients. A rate limit is out of scope; a proxy or a firewall can add one.

### D5. The project registry

Command line: `--project <name>=<path>`, repeatable, only with `--http`.

- `<name>` matches `[A-Za-z0-9_.-]{1,64}`. A bad or repeated name is a usage error (status 2).
- `<path>` is made absolute against the working directory and made canonical at start. A path that does not exist stops the start with status 1. Two names for one canonical path are a usage error (status 2), because two sessions on one slot have two advance mutexes. The registry does not open the graph at start.
- No `--project`: `main.rs::mcp` starts the one session at start, exactly as on standard input and output, and serves `Registry::single(session)`. The tools get no `project` argument. A bad `--store` or `GIRAPH_INDEX_URL` then stops the start with status 1, as on standard input and output.
- With projects: `main.rs::mcp` runs `StoreUrl::parse` once at start, so a bad store URL stops the start with status 1.

`Session::start` runs `marker::open` in `spawn_blocking`, as `open_late` does. Thus a project open never stops the one runtime thread, and the server answers `ping` and the calls of other projects while a project opens. The owner is `Session`, so the registry needs no special case.

`Registry` state, under one `std::sync::Mutex`:

```
projects: Vec<(String, PathBuf)>                                  // registration order, fixed
entries:  BTreeMap<String, (u64 last_use, Arc<OnceCell<Arc<Session>>>)>
evicted:  BTreeMap<String, Weak<OnceCell<Arc<Session>>>>
clock:    u64
```

`Registry::call(name, args)`:

1. Remove the key `project` from `args`. With 2 or more projects, an absent or `null` value is the tool error `project is required; projects: <names>`. With 1 project, an absent value means that project. A value that is not a registered name is the tool error `unknown project <x>; projects: <names>`.
2. Under the mutex:
   1. Find the entry. On a miss, remove the `Weak` of the project from `evicted` and call `Weak::upgrade`. When the upgrade succeeds, insert that cell again. Else insert a new empty cell.
   2. Set `last_use`.
   3. When the map has more than 8 entries, remove the entry with the smallest `last_use`, and put a `Weak` of its cell into `evicted`.
   4. Remove each `Weak` of `evicted` that no longer upgrades.
   5. Clone the `Arc` of the cell. Release the mutex.
3. `cell.get_or_try_init(|| Session::start(path, store, vectors, model, Writes::No))`, in a spawned task, as `Session::open` does today.
4. `session.call(name, args)`.

The clone in step 2.5 is the lease. It happens under the mutex. An evicted entry stays alive while a call or its open task holds it. A later call of the same project finds it through its `Weak` and makes it resident again. Thus each registered project has at most one live session, one advance mutex, and one open. `Weak::upgrade` is atomic against the drop of the last `Arc`, so a revived cell is never a dropped one. The drop of the last `Arc` closes the store (sqlx closes the pool connections on drop). `Registry::close` at shutdown calls `Session::close` on each resident entry.

Discarded: a clone of the `Arc` after the mutex. The TLA+ model (D9) shows a trace where the entry is dropped between the two steps. Discarded: an explicit async close of an evicted session with a lease counter. The drop of the `Arc` gives the same result with no counter. Discarded: a new cell on each miss (the first version of this design). A held evicted entry and the new entry are then two live sessions on one slot (D9, `design_review_reinsert.cfg`).

The memory ceiling: at most 8 resident entries, and at most one live session for each registered project. Each live session holds its fold cache, its view cache, and the caches that later changes add to `Server`, for example the community cache of `add-community-detection` D7. A live session holds up to 3 folds at the peak of a call: the fold of the view and 2 folds of a `branch_impact` call (add-branch-impact-tool D3). Thus the ceiling is 8 sessions and up to 24 folds. Docs state this ceiling.

`tools/list` with registered projects: the static `tools::list()`, with `"project": {"type": "string", "enum": [<names in registration order>]}` added to the `properties` of each input schema. With 2 or more projects, `project` is also in `required`. The registry adds the key and removes it, so `check_args` and the tool code do not change. The list needs no started session. `semantic_search` is absent, because `--vectors` with projects stops the start (D6). Without `--project`, the list is the list of the started session, as on standard input and output, so the single-project bytes do not change.

`add-multi-repo-graph` adds a `repo` argument inside a session. The two arguments compose: `project` selects a session, and `repo` selects a repository inside a workspace session. The registry treats a session as opaque. `--workspace` with `--project` is a usage error (status 2), and `--http --workspace` serves `Registry::single(<workspace session>)` (add-multi-repo-graph, "Composition with other changes").

### D6. Store and vector options with many projects

With more than one `--project`:

- Two projects of different graph repositories that share a store location stop the start with status 1. Two projects with one location and one slot also stop it. The check calls `serve::store_location` (add-multi-repo-graph D4) for each project. It thus covers `--store`, `GIRAPH_INDEX_URL`, the `giraph.indexUrl` of each project, and one `GIRAPH_INDEX_NAMESPACE` on Postgres. Example: `--store sqlite:<dir>` gives every project `<dir>/main.sqlite`, and `prune_slots` of one project would drop the slots of the other. `sqlite:` (one directory per graph repository) and `memory:` work. Two worktrees of one graph repository share the default `sqlite:` directory with different slots, and they pass: `prune_slots` of each keeps the slot of the other, because that slot is a live linked worktree. Limit: the check skips a project that has no graph repository at start. A late `giraph init` in that project is not checked. Docs state this limit. The first change that lands of this change and `add-multi-repo-graph` adds `store_location`.
- `--vectors` stops the start with status 1. Each session would load its own embedding model.

### D7. MCP resources

`protocol.rs` adds the `resources` capability and the methods `resources/list` and `resources/read` for both transports. The handler is shared, so standard input and output gets them too. This is an addition: no current answer changes.

| URI (Uniform Resource Identifier) | MIME type | Content |
|---|---|---|
| `giraph://status` | `application/json` | `serde_json::to_string` of the `graph_status` result of the first project. |
| `giraph://tools` | `text/markdown` | The asset `crates/giraph/assets/tools.md`. |
| `giraph://report` | `text/markdown` | The `text` of the `graph_report` result of the first project. Listed only when the tool `graph_report` exists (add-orientation-report D8). |
| `giraph://status/<name>` | `application/json` | The `graph_status` result for project `<name>`. Listed only when projects are registered. |
| `giraph://report/<name>` | `text/markdown` | The `graph_report` text for project `<name>`. Listed only when projects are registered and `graph_report` exists. |

`resources/list` gives the URIs in this order: `giraph://status`, `giraph://tools`, `giraph://report`, each `giraph://status/<name>` in registration order, then each `giraph://report/<name>` in registration order. A resource has no arguments. `resources/read` of a status URI runs `Registry::call("graph_status", session.status_args())`, so the content equals the tool result. `Session::status_args()` is `{}` in single mode and `{"repo": "*"}` in workspace mode (add-multi-repo-graph). A report URI runs `Registry::call("graph_report", {})`. An unknown URI is the JSON-RPC error `-32002` (resource not found).

`assets/tools.md` is one short page: one line for each tool that names the question it answers. `add-agent-install` reuses this file as the body of its skill file, so one file owns the text "which tool answers which question". A unit test checks that each name of `tools::list()` occurs in `tools.md`. Under `cfg(feature = "embed")`, the test also checks the name of `semantic::schema()`. Each later change that adds a tool adds its line to `tools.md`, or this test fails. The first of this change and `add-agent-install` that lands creates the asset and the test. The other change reuses them.

The existing requirement "MCP server command" lists the methods that the server answers. The spec delta modifies it: it adds the two resource methods and the `resources` capability, it ties standard input and output to the absence of `--http`, and it states the cancel rule of each transport (D2).

### D8. Determinism and fingerprint

The change does not touch extraction or the graph format. The engine fingerprint does not change. A tool result over HTTP is the same `serde_json::Value` as over standard input and output, made by the same `Session::call`. The `project` key is removed before the call, so it does not reach the result.

### D9. Session lifecycle model (TLA+)

`design.tla` and `design.cfg` model the first version of D5: the registry mutex, the LRU eviction, the single open of a cell, the waiters, the cancel of a call, and the drop of an evicted entry. `Cap = 2` stands for 8. Three projects force evictions. `MaxEntries` bounds the entry ids. With `MaxEntries = 3`, each project gets one entry id, so `design.cfg` has no re-insert.

Safety invariants: `ResidentBound`, `OneEntryPerProject`, `NoUseAfterClose`, `ResidentLive`, `OpenOnce`. Liveness: `EvictedDropped` (an evicted entry with no holder is dropped) and `NoStuckWait` (a waiter does not wait forever). The liveness needs strong fairness on `Resume` and `BeginOpen`. That stands for the FIFO (first in, first out) semaphore of `tokio::sync::OnceCell`. With weak fairness, TLC found a trace where one call starts and fails new opens and starves a waiter. The design depends on the FIFO order, not on the tool deadline. No fairness is on `Finish`.

`design_discarded.cfg` sets `LeaseOutsideLock = TRUE`. TLC must report a `NoUseAfterClose` violation for it.

`design_review.tla` (EXTENDS `design`) adds the re-insert checks `OneLivePerProject`, `OpenOncePerProject`, `LiveBound`, and `LiveBoundCalls`, and `SpecR`: the revive through the `Weak` of D5 step 2.1. `SpecR` is the model of the D5 of this document. The results are in the section "Model-check record".

The abstraction does not cover the HTTP connections. The close of a request cancels its call, which is the `Finish` action of the model. The abstraction has no shutdown action; D2 states the rule for an open task that ends after `Registry::close`.

### D10. Errors

| Case | Result |
|---|---|
| Bad `--http` address, `--http` without a value, host name in place of an IP, bad or repeated project name, two names for one canonical path, `--project`, `--token-file`, or `--allowed-host` without `--http`, `--workspace` with `--project` | Usage error, status 2. The text starts with `usage: `. |
| `--http` and no token | Status 1, names the token rule. |
| Token file not readable, empty token, token shorter than 16 bytes | Status 1. |
| Project path does not exist | Status 1. |
| Bad store URL | Status 1. |
| Two projects with one store location, or `--vectors` with more than one project | Status 1, names D6. |
| Bind fails (port in use) | Status 1. |
| Absent `project` with 2 or more projects, unknown `project` | Tool error (`isError` true). |
| Project without a graph repository | The tool error of today (mcp-serve-without-graph). |

### D11. Test plan

- Unit (`serve::http`): the gate gives 404 for another path, 401 for no header, 401 for a wrong token, 401 for a token with a wrong length, and passes the right token. Each 401 and 404 has `Connection: close`.
- Unit (`main.rs` parse): `--http 127.0.0.1:8765` without a token exits with status 1; `--http localhost:1` exits with status 2; `--http` alone exits with status 2; two names for one path exit with status 2.
- Unit (`serve::registry`): with 9 projects, the 9th call evicts the least recently used entry; an evicted entry that a call holds stays usable; a call of that project while the entry is held revives the same cell and opens no second session; an unknown project is a tool error; with 2 projects, an absent `project` is a tool error; `project` is absent from the arguments that the session sees.
- Integration (`tests/mcp_http.rs`): start `giraph mcp --http 127.0.0.1:0`-style on a free port with a token; run `initialize`, `tools/list`, and `search_nodes` over HTTP and over standard input and output at the same view; compare the result bytes. Read `giraph://status` and compare it with `graph_status`.
- Integration: a request with an `Origin` header gets 403. A request with a `Host` of `--allowed-host` passes, and another `Host` gets 403.
- Integration: open 64 idle TCP connections, then make an authenticated call. The call succeeds after the header read timeout. The test passes a short timeout through the test constructor of `serve::http::serve`.
- Integration: one client pings while the first call of a second client opens a project with `GIRAPH_MCP_OPEN_PAUSE_MS`. The ping answer comes before the open ends.
- Integration: a tool call over HTTP that runs past `GIRAPH_MCP_DEADLINE_SECS` gives the tool error `timed out`. A client that closes the request during a call gets no response, and the slot keeps its old revision.
- Integration: no git child process sees `GIRAPH_MCP_TOKEN` (a fixture `git` wrapper on `PATH` records its environment).
- Unit: each tool name occurs in `assets/tools.md`, also `semantic_search` under `embed`.
- Unix only: after 9 projects, the file handles of the evicted SQLite slot are closed (count `/dev/fd` entries). This checks the drop assumption of D5.

## Risks / Trade-offs

- [The drop of sqlx pools closes connections without waiting] → The index store is a cache. A test checks that the handles close (D11).
- [8 resident folds use much memory for large repositories] → Docs name the ceiling. A later change can make the limit a flag.
- [A token on every start is one more step for a local user] → One `GIRAPH_MCP_TOKEN` line. Standard input and output needs no token.
- [`rmcp` changes its `Origin`, `Host`, or stateless defaults] → The tests of D11 pin the 403 answers and the cancel rule.

## Migration Plan

No migration. Without `--http`, nothing changes except the two new resource methods. Rollback: remove the flag.

## Open Questions

None. TLS and the token scope are resolved in D3.

## Model-check record

SANY parses `design.tla` with no error. TLC 2.19 (rev 5a47802), 4 workers, on 2026-11-17:

| Config | Result | States | Depth |
|---|---|---|---|
| `design.cfg` (lease under the mutex, no re-insert) | No error. All 6 invariants and the 2 liveness properties hold. | 617,533 generated, 115,798 distinct | 20 |
| `design_discarded.cfg` (`LeaseOutsideLock = TRUE`) | `NoUseAfterClose` is violated in 7 states. A call finds entry 1, another call evicts and drops it, and then the first call takes the lease of a closed entry. | 1,232 generated, 653 distinct | 7 |

The result is evidence about this finite abstraction (`Cap = 2`, 3 projects, 2 calls, 3 entry ids). It is not a proof of the Rust code.

## Review outcome

The Opus design review (task 1.4) ran on 2026-11-17. It re-ran the model of the author and added `design_review.tla`.

TLA+ result. SANY parses `design.tla` and `design_review.tla` with no error.

| Config | Spec | Result |
|---|---|---|
| `design.cfg` | `Spec` | No error, as in the record above. |
| `design_discarded.cfg` | `Spec` | `NoUseAfterClose` is violated at depth 7, as recorded. |
| `design_review_reinsert.cfg` (`MaxEntries = 5`) | `Spec` | `OneLivePerProject` is violated with a trace of 8 states. |
| `design_review_boundcalls.cfg` (`MaxEntries = 5`, no `OneLivePerProject`) | `Spec` | `LiveBoundCalls` is violated: 5 live entries with `Cap = 2` and 2 calls, because a cancelled call leaves its open task running. |
| `design_review_bound.cfg` | `Spec` | `LiveBound` is violated at depth 5. |
| `design_review_revive_safety.cfg` (`MaxEntries = 5`) | `SpecR` | No error. 164,406,469 generated, 25,312,354 distinct, depth 39. |
| `design_review_revive.cfg` (`MaxEntries = 3`, liveness) | `SpecR` | No error. `EvictedDroppedR` and `NoStuckWait` hold. 931,405 generated, 169,522 distinct, depth 21. |

The liveness runs with `MaxEntries` 4 and 5 stopped after more than 20 minutes. Those sizes are unchecked. The D5 of this document is `SpecR`.

Findings:

| Finding | Severity | Outcome |
|---|---|---|
| An evicted live entry and a re-inserted entry give two sessions on one slot; the ceiling of 8 fails | major | Fixed. D5 keeps a `Weak` of each evicted cell and revives it on a miss. The ceiling is "8 resident entries; at most one live session per registered project". D9 and this section record `SpecR`. Dismissed part: "set `MaxEntries` above the project count in `design.cfg`". `design.cfg` stays the record of the first version, and with `MaxEntries = 5` it is `design_review_reinsert.cfg`. |
| `Session::start` runs `marker::open` on the one runtime thread | major | Fixed. `Session::start` runs it in `spawn_blocking` (D5). D11 adds the ping test. |
| The tokenless loopback bind is public behind a proxy; the default `Host` list refuses a forwarded `Host` | major | Fixed. Every `--http` start needs a token (D3). `--allowed-host` maps to `with_allowed_hosts` (D3). Task 4.1 adds a proxy configuration to `docs/mcp-server.md`. |
| 64 idle connections hold every permit before the gate | major | Fixed. D2 adds the header read timeout of 10 s, the idle limit of 30 s, and the stateless mode. D3 adds `Connection: close`. D4 adds the row and the threat that stays. D11 adds the test. |
| A write tool (`record_finding`) over HTTP breaks the read-only premise | major | Fixed by the owner that add-work-memory D8 already defines: `Writes` in `Server::tools`. The registry starts each session with `Writes::No` (D5). D4 adds the row. Dismissed part: `--allow-writes`. add-work-memory D8 discards writes over HTTP until a token scope exists. |
| `tools/list` before the first call; start errors show only as tool errors | minor | Fixed. Without `--project`, the session starts at start. With projects, `StoreUrl::parse` runs at start, and `tools/list` is the static list plus `project` (D5). |
| An absent `project` with 2 or more projects silently means the first project | minor | Fixed. `project` is required with 2 or more projects (D5, spec). |
| Two names for one canonical path give two sessions on one slot | minor | Fixed. Usage error, status 2 (D5, D10). |
| The default address `127.0.0.1:8765` cannot be used | minor | Fixed. `--http` needs a value, and the spec and the proposal have no default. |
| `rmcp` 3.8 facts: `#[non_exhaustive]` config, stateless `2026-07-28` | minor | Fixed. D2 uses the builder methods and one stateless mode for all versions. The spec states the cancel rule of each transport. D11 adds the deadline and cancel tests over HTTP. The test of `notifications/cancelled` in the stateful mode is dismissed: the server does not use that mode. |
| Git children inherit `GIRAPH_MCP_TOKEN` | minor | Fixed. `main.rs::mcp` removes the variable before it builds the runtime (D3). D11 adds the test. |
| The model has no shutdown action; the record claims too much | minor | Fixed. D2 states the late-open rule. D9 and this section list the review configs and the limits. |

Cross-change findings:

| Finding | Outcome |
|---|---|
| add-multi-repo-graph asks for `store_location` in D6, `Session::status_args()` for `giraph://status`, the `--workspace` usage error, and `--http --workspace` | Fixed in D5, D6, D7, and D10. The first change that lands of the two adds `store_location`. |
| Nobody owns `giraph://report` | Fixed. D7 lists `giraph://report` and `giraph://report/<name>` at fixed places. add-orientation-report D8 says that a later change adds the row; this change is that owner. |
| Each change that adds a tool must add a line to `tools.md` | Fixed for the test in D7 (also `semantic_search` under `embed`). The task line in each other change (branch_impact, communities, get_community, bridges, hubs, cycles, path, query, doc_search, doc_links, record_finding, findings, get_text, graph_report) is outside this change directory. Those changes must add it. |
| The status-2 rule needs one owner | Fixed. D3 and D10 use the `usage: ` rule of add-graph-exports D6. |
| Memory per resident session grows with other changes | Fixed. D5 names the caches of each live session. |

## Implementation deviations

The implementation follows D1 to D11 with these deviations. Each row names the reason.

| Design text | Implementation | Reason |
|---|---|---|
| D2 step 3: a separate idle limit of 30 s | No separate timer. | hyper 1.12 starts the header read timeout again at each wait for a next request head. Thus a keep-alive connection with no request in progress closes after 10 s, before 30 s. |
| D2: the shutdown cancellation token of `rmcp` | `serve::http` sends a stop to each connection, and each connection calls the hyper `graceful_shutdown`. | The `rmcp` token ends each open request at once with an empty response. The hyper shutdown lets an open request finish, and the server waits at most one tool deadline. |
| D4, D5: the session gets `Writes::No` (add-work-memory D8) | No `Writes` type. | This base has no write tool, so `Writes` has no effect. add-work-memory adds the type. Its new parameter of `Session::start` makes the compiler name the call of `serve::registry`, which then passes `Writes::No`. |
| D5, D6: `--vectors` with more than one project stops the start | `--vectors` with any `--project` stops the start (status 1). | D5 says that `tools/list` with projects has no `semantic_search`. One rule for one and for many projects keeps the static list true. |
| D7: `Session::status_args()` (add-multi-repo-graph) | The status read sends `{}`, plus `project` with projects. | This base has no workspace mode. add-multi-repo-graph adds `status_args`. |
| D7: `giraph://report` and `giraph://report/<name>` | Not listed. | The tool `graph_report` does not exist in this base (add-orientation-report). That change adds the rows at the places that D7 names. |
| D7: a tool error of a status read | The JSON-RPC error `-32603` with the tool error text. | D7 names no error for this case. A resource has no `isError` field. |
| D11: a cancelled call over HTTP keeps the old revision of the slot | The test closes the request during a paused call. It checks the log line `call cancelled` of the cancel arm (feature `test-seams`), and then that the server still answers. | The drop path is the one of standard input and output (`select!` on the request token in `Mcp::bounded`). `rmcp` cancels that token when hyper drops the request. The cancel tests of standard input and output check the revision after that drop. |

Shared helpers that this change adds, because no earlier change in its base added them:

- The `usage: ` rule of add-graph-exports D6 in `main.rs`: a text that starts with `usage: ` gives status 2.
- `crates/giraph/assets/tools.md` and its test `serve::registry::tests::tools_md_names_every_tool`, also for `semantic_search` under `embed`.
- `serve::store_location` (add-multi-repo-graph D4), beside `store_args` in `serve/mod.rs`, with its unit test.

## Pre-merge review

The Opus pre-merge review of the branch ran on 2026-11-17. This section records the outcome of each finding.

| Finding | Severity | Outcome |
|---|---|---|
| `check_stores` refuses two worktrees of one repository on the default `sqlite:` store, though their slots differ | minor | Fixed. `check_stores` refuses one location only for two graph repositories, or for one slot (D6). The test `two_worktrees_of_one_repository` serves both worktrees. `docs/mcp-server.md` states the rule. |
| `deadline_and_closed_request` passes also when the close does not cancel the call | minor | Fixed. `Mcp::bounded` logs `call cancelled` in its cancel arm (feature `test-seams`). The test waits for that line after the close. A cancel that does not arrive gives `timed out` after 1 s and no line. |
| `read_resource` uses the deadline but not the cancel of the request | minor | Fixed. `Mcp::bounded` is the one owner of the deadline and the cancel. `call_tool` and `read_resource` both use it. |
| No test of the shutdown path (D2) | minor | Fixed. The Unix test `sigterm_lets_an_open_call_finish` sends SIGTERM during a paused call. It checks the answer 200, the exit status 0, and an exit within one deadline. |
| A lasting `accept` error spins the runtime thread | minor | Fixed. The accept loop waits 100 ms after each failed `accept`. No test: the test cannot cause descriptor exhaustion in a reliable way. |
| `check_stores` does not check a project that gets its graph repository after the start | minor | Recorded as a limit in D6 and in `docs/mcp-server.md`. A check in `Registry::call` is discarded for now: the case needs a late `giraph init` and a shared explicit store. |
| D2 and D4 still name an idle limit of 30 s and the `rmcp` shutdown token | minor | Fixed. D2 step 3, the D2 config table, the D2 shutdown text, and the D4 row "Network to listener" state the implemented controls. The table "Implementation deviations" keeps the history. |
