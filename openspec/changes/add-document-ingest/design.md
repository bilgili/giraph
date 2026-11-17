# Design: document ingest

## Context

giraph keeps a deterministic code graph: the same source commit and the same giraph version give the same delta bytes. The embedding store (`openspec/changes/archive/2026-10-29-add-embedding-store/design.md`) adds a non-deterministic cache beside the graph. It keeps content-addressed rows, a hook queue, and a supervised drain in the watcher. This change adds a second cache of the same type for documents. An external extractor command reads each document, and an LLM (large language model) can be behind that command.

Facts from the code at the snapshot of branch `graphify-features` (commit `f6df25f`):

- `embed/queue.rs` owns the queue protocol: `append`, `pending`, `drain`, `seal`, the `EmbedCommit` trait, and `LineError`. The module uses only the standard library and `crate::platform`. The TLC (TLA+ model checker) run of `archive/2026-10-29-add-embedding-store/design.tla` checks this protocol.
- `queue::drain_within` deletes the sealed file only after its last line (step 5). A killed drain child starts again at line 1 of the sealed file.
- `drain_within` hard-codes the log prefix `giraph embed:`, the message `not a graph commit id`, and the count `Drained::Done { embedded, .. }`.
- `hook::worker` calls `sync::run`, then `embed::enqueue`, then `gc --auto`. `watch::cycle` does the same with the list `created`.
- `hook::targets` gives `post-checkout` one target only when its flag is 1 (a branch checkout).
- `watch/daemon.rs` starts `drain_loop` only with the cargo feature `embed`.
- `repo::tree::GitTree` lists `ls-tree -r` blobs with their object ids, but it does not expose the ids.
- `serve::Server::call_once` resolves the view, opens the index read transaction (`advance::read_at`), applies the working overlay, and then calls one tool.
- `query::name_hit` holds the `callers` name rule.
- On Unix, `platform::WorkerTree::spawn` calls `process_group(0)` and sets `GIRAPH_SUPERVISOR_PID` (`platform/unix.rs:55`). A spawned child leads its own process group. `terminate` kills that group only.
- `platform::open_private` always sets `truncate(false)` (`unix.rs:529`, `windows.rs:1025`).
- The target build of `serde_json` has the features `alloc`, `default`, and `std`. It has no `preserve_order`: only a build-dependency of tree-sitter turns it on, and resolver 3 does not merge build-dependency features into the target build. So `json!` writes object keys in sorted order.

The design author used Read and Grep. The design review used Serena, Read, and Bash.

## Goals / Non-Goals

Goals:

- Keep the graph repository, the deltas, the tags, the notes, and the engine fingerprint unchanged.
- Give an agent two MCP (Model Context Protocol) tools: `doc_search` and `doc_links`.
- Keep the hooks fast and offline: a hook appends one queue line and runs no extractor.
- Keep giraph free of LLM credentials and network code.
- Put the command and the tools in the default build.

Non-goals:

- Audio, video, web pages, and URLs.
- Text conversion of PDF (Portable Document Format) files and images in giraph. The extractor command owns it.
- Document nodes or document edges in the graph.
- Concepts of uncommitted document edits.
- Concepts of old commits in the MCP tools. The tools read the tree of `source_head` only.
- A Postgres document store, and a share of the document store between machines.

## Decisions

### D1. The document store is a directory of immutable JSON files

The store is `<graph common dir>/giraph/docs/v1/`. It holds these files:

| Path | Content |
|---|---|
| `current` | The list of probed fingerprints (D4). |
| `<fp>/<blob>.json` | One entry (D5). |
| `<fp>/<blob>.failed` | One failure marker, an empty file (D7). |
| `tmp/` | The temporary files of all fingerprints. |

`<fp>` is the extractor fingerprint (32 hex characters) and `<blob>` is the git blob id (40 hex characters).

`docs::store` writes an entry in three steps:

1. Create `tmp/<pid>-<n>` with an exclusive create (`create_new`, mode 0600, `O_NOFOLLOW`) through the new `platform::create_private`. On `ErrorKind::AlreadyExists`, the writer takes the next `n`.
2. Write the complete entry and call `sync_all` on the file.
3. Call `platform::rename_noreplace` to `<fp>/<blob>.json`. An `ErrorKind::AlreadyExists` error counts as done, and the writer deletes its temporary file.

The writer matches `ErrorKind::AlreadyExists`, not a raw `EEXIST`, because Windows `MoveFileExW` returns `ERROR_ALREADY_EXISTS`. `tmp/` and `<fp>/` are in one directory tree on one file system, so the rename stays atomic.

The exclusive create gives each temporary file one writer. A stale file of a killed writer never gets a second writer, so no torn tail can get a name. So an entry never changes after it exists, and a reader sees no entry or one complete entry. Directories have mode 0700 through `state::private_dir`.

Each `giraph docs` run and each drain child deletes the files in `tmp/` older than 24 hours. One sweep covers every fingerprint.

Discarded: a SQLite table beside the vector tables. The vector store is in the feature `embed`, and SQL gives nothing that the read pattern needs (D9). A directory also makes "delete the cache" one `rm -r`.

Discarded: a rename that replaces. Two runs of an LLM give two answers, so an entry could change under the server cache. The model mutant `Replace` shows the violation of `EntryStable`.

Discarded: a truncate on open. It repairs a reused name, but it does not stop two live writers that share a name. The model mutant `m-noexcl` shows the violation of `AllWritten`.

### D2. The document domain

`docs::domain::documents(blobs: &BTreeMap<String, String>) -> Vec<Doc>` lists the documents of a committed tree. `Doc` is `{path, blob, media_type}`. The rule:

- The mode is `100644` or `100755`. `GitTree::open` already applies this rule and skips non-UTF-8 paths.
- The extension, compared without ASCII case, is in the table below.
- The exclude predicate of `add-index-exclude-file` applies (see "Composition with other changes"). This change adds no exclude rule of its own.

| Extension | `media_type` |
|---|---|
| `.md`, `.markdown` | `text/markdown` |
| `.mdx` | `text/mdx` |
| `.rst` | `text/x-rst` |
| `.txt` | `text/plain` |
| `.pdf` | `application/pdf` |
| `.png` | `image/png` |
| `.jpg`, `.jpeg` | `image/jpeg` |
| `.svg` | `image/svg+xml` |

`GitTree` gets one accessor, `pub fn blobs(&self) -> &BTreeMap<String, String>` (path to object id). The domain is pure over that map, so a unit test needs no git.

The size limit of a document is 8 MiB (`DOC_MAX_BYTES`). The engine limit `MAX_FILE_BYTES` (1 MiB) is too small for PDF files. `docs::extract` reads the bytes through `repo::read::blob(oid, max_bytes)`, which gives the size before it reads the bytes.

Two documents are `skipped`, not failed:

- A blob over 8 MiB.
- A Git LFS (Large File Storage) pointer: a blob that starts with `version https://git-lfs.github.com/spec/v1`. A `.pdf` or `.png` that Git LFS tracks is such a pointer of about 130 bytes.

A skipped document gets no extract request, no failure marker, and one log line. It does not change the exit status.

### D3. The extractor protocol, version 1

The command line comes from `giraph.docExtractor` in the common config of the source repository (`embed::source_config`). A worktree config, `.giraph.toml`, and the repository content cannot set it. giraph runs it as git runs `core.editor`:

- On Unix: `/bin/sh -c <line>`.
- On Windows: `cmd.exe` with `CommandExt::raw_arg(format!("/d /s /c \"{line}\""))`. The MSVC quoting of Rust writes an inner quote as `\"`, and `cmd.exe` does not read that form.
- The working directory is the top of the worktree.

Each request starts one process. The process reads one JSON (JavaScript Object Notation) object on standard input and writes one JSON value on standard output.

Version request and answer:

```json
{"protocol": 1, "op": "version"}
{"version": "my-extractor 0.3 claude-x"}
```

The version is a non-empty string of at most 256 bytes with no control character. Another value is a version failure.

Extract request and answer:

```json
{"protocol": 1, "op": "extract", "path": "docs/design.md", "blob": "<40 hex>",
 "media_type": "text/markdown", "content_base64": "<base64 of the bytes>"}
{"version": "my-extractor 0.3 claude-x",
 "concepts": [{"name": "Fold cache", "summary": "...", "span": [12, 40], "mentions": ["FoldCache", "graph.fold"]}]}
```

The extract answer carries `version`, because each request starts a new process. An extractor that a user upgrades after the probe can answer a request. A `version` that differs from the probe is a version change (D7, D12), and giraph writes no entry for that answer.

The bytes go as standard base64 with padding, because JSON has no byte string. `docs::extract` holds a short base64 encoder (about 20 lines), so the change adds no dependency.

The client rules:

- The client spawns the process with `platform::WorkerTree::spawn_extractor`. This variant of `spawn` does not set `GIRAPH_SUPERVISOR_PID`. Otherwise a giraph command in the extractor calls `worker_init`, sees a parent other than that pid, and kills its own group, which is the extractor.
- The environment is the environment of giraph minus `GIT_*` and `platform::LINK_ENV`. The extractor reads its LLM credential from that environment. giraph never reads it.
- A writer thread writes the request and closes standard input.
- A reader thread reads at most 1 MiB plus one byte of standard output and sends the bytes over a channel. More is a failure.
- A third thread keeps the last 4 KiB of standard error.
- The main thread waits with `recv_timeout(EXTRACT_TIMEOUT)`. `EXTRACT_TIMEOUT` is 120 seconds. After the answer, it waits for the exit status in the time that remains.
- At the limit, or after the exit status, the main thread calls `terminate(GRACE)` on the tree and joins the three threads. The pipes close when the tree ends. A grandchild that keeps standard output open gives a timeout.
- A non-zero exit status, a timeout, an answer over 1 MiB, bad JSON, or a break of the concept limits is a failure. A failure writes no entry and logs one line: `giraph docs: <path> (<blob>): <why>: <stderr tail>`. A success drops the standard error tail.

Concept limits (`docs::entry::validate`): at most 1,000 concepts; `name` non-empty and at most 256 bytes; `summary` at most 4,096 bytes; `span` is `[first, last]` with `0 <= first <= last`; `mentions` at most 64 non-empty strings of at most 256 bytes. A break rejects the whole answer.

The extractor tree has one owner, `platform`. The drain child and `giraph docs` must end the extractor tree when they end:

- On Unix, the extractor leads its own process group, so a kill of the drain group does not reach it. `spawn_extractor` stores the extractor group id in a static atomic, and the end of the tree clears it.
- `giraph docs` installs a handler for `SIGTERM`, `SIGINT`, `SIGHUP`, and `SIGQUIT`. `SIGHUP` covers a closed terminal of a foreground run, because the terminal does not reach the extractor group. The handler calls `kill(-pgid, SIGKILL)` when the atomic is not 0, and then `_exit`. Both calls are async-signal-safe. Both forms of `giraph docs` install it (I2).
- `watch_supervisor` sends the same kill before it kills its own group.
- No grace applies, because an extractor holds no git lock.
- On Windows, `spawn` sets no `CREATE_BREAKAWAY_FROM_JOB`, so the extractor stays in the job of the drain child. No change applies.

Discarded: truncation of an answer that breaks a limit. A strict rule is smaller and makes a bad extractor visible.

Discarded: one long-lived extractor process with many requests. One process per request gives a clean timeout and no framing protocol. The process start cost is small against an LLM call.

### D4. The extractor fingerprint and the `current` list

`fp = hex(blake3(lp("giraph-doc-extractor") ‖ lp("1") ‖ lp(command line) ‖ lp(version))[0..16])`. `lp` is the length prefix of `emb_key` (u32 little endian, then the bytes).

`current` is the list of probed fingerprints, newest first, at most 4 lines. Each line is `<fp> <version>`.

Each `giraph docs` run and each drain child sends the version request first. A failure of the version request extracts nothing. After a good answer, the writer moves `fp` to the front of the list, adds it when it is new, and keeps the first 4 lines. It writes `current` through a temporary file in `tmp/` and a rename that replaces. Then it sends the extract requests. When `fp` was not first, `giraph docs` prints one line: `new extractor fingerprint: N documents to extract`.

The MCP server reads only `current`. For each blob of the view, it takes the entry of the first listed fingerprint that has one. The concept key names the fingerprint (D5), so a key stays unambiguous. The server never runs the extractor and never reads `giraph.docExtractor`. So the server holds no command and no credential.

So an extractor upgrade does not empty the tools. The old entries serve the blobs until the drain writes new ones, and `coverage.stale` counts them. A command line change works the same way.

Two writers of `current` can race, and the last rename wins. A lost fingerprint comes back at the next probe of that extractor.

A version string that changes on each probe (a date, or a model alias) gives a new fingerprint for each drain child. Each child then extracts the tree again. The warning line makes this visible, and `docs/document-ingest.md` says that the version must change only when the output changes.

Discarded: a version probe in the server. The server would run a user command at query time, and an MCP client could then make the server spend LLM money.

Discarded: one fingerprint in `current`. The pointer changes before the new entries exist, so an upgrade gives zero coverage for hours.

Discarded: a pointer per command line hash. The server would then need the git config.

### D5. The entry format

```json
{"schema": 1, "blob": "<40 hex>", "fp": "<32 hex>", "media_type": "text/markdown",
 "concepts": [{"name": "...", "summary": "...", "span": [12, 40], "mentions": ["..."]}]}
```

- giraph writes each entry from `#[derive(Serialize)]` structs. The fields come out in declaration order, whatever the `serde_json` features are. giraph never writes the object of the extractor back.
- The concepts are in the order of `span`, then `name`, then `summary`, then `mentions` (byte order). The extractor order is not kept.
- `entry::validate` removes identical concepts (all four fields equal) after the sort and before it assigns the index.
- The entry holds no path. One blob can be at many paths, and the paths come from the view tree at query time.
- The entry holds no node id. Links come from the fold at query time (D8).
- A reader refuses an entry whose `schema`, `blob`, or `fp` does not match its file name. It logs one line and treats the entry as absent.

The concept key is `<fp>:<blob>:<index>`. `<index>` is the position in the sorted list. The entry is immutable (D1), so the key names one concept for all time.

### D6. One queue protocol, two queue instances

`embed/queue.rs` moves to `crate::queue` (`src/queue.rs`). The protocol does not change. It gets one parameter:

```rust
pub struct Files { pub name: &'static str, pub queue: &'static str, pub draining: &'static str, pub lock: &'static str }
pub const EMBED: Files = Files { name: "embed", queue: "embed.queue", draining: "embed.queue.draining", lock: "embed.lock" };
pub const DOCS: Files = Files { name: "docs", queue: "docs.queue", draining: "docs.queue.draining", lock: "docs.lock" };
```

- `append`, `pending`, and `drain` take `&Files`.
- The log prefix is `giraph <name>:`.
- The messages and counts are neutral: `not a commit id`, and `Drained::Done { done, skipped }`.
- The trait `EmbedCommit` becomes `queue::Step` with `fn run(&mut self, line: &str) -> Result<(), LineError>`.
- No `embed::queue` re-export stays, because the new parameter breaks the old signatures anyway. Task 2.0 moves all callers. No other in-flight change touches `embed/queue.rs`.

The two instances use different files and different locks, so they do not interact. The embed model covers each instance alone.

Discarded: a copy of `embed/queue.rs` in `docs/`. Two copies of a model-checked protocol drift apart.

### D7. The queue line is a trigger, and the drain step

A document queue line is a trigger. It tells the drain that `HEAD` can have new documents. The drain reads `HEAD` again and uses the line text only in log lines. The server reads only the tree of `source_head`, so the documents of an older commit have no reader. `giraph docs --rev` stays for explicit history.

`docs::enqueue(repo, top) -> Option<String>` is the gate and the append. It returns a message when it did not queue the line. The rules:

- The producers are `post-commit`, `post-merge`, `post-rewrite`, `post-checkout` with the flag 1 (a branch checkout), and the watcher cycle when `created` is not empty. The watcher cycle covers heads that no hook reports, for example `reset --hard`.
- Each producer run appends one line: the 40-hex source commit id of `HEAD`. An unborn `HEAD` appends nothing.
- The gate reads `giraph.docExtractor` with one `git config` child. A missing key appends nothing. The gate does not parse the command.
- `hook::worker` calls `docs::enqueue` after `embed::enqueue` and before `res?`. So a failed sync still queues the line. `watch::cycle` calls it after `embed::enqueue`.

`docs::run::Drainer` implements `queue::Step`. The first line of a drain child does the work:

1. Send the version request and update `current` (D4).
2. Resolve `HEAD` of the worktree to a source commit, and list its documents (D2).
3. Drop the documents with an entry under `fp`.
4. Drop the documents with a failure marker under `fp` that is less than 24 hours old (`FAIL_TTL`).
5. Extract the rest one at a time, in path order, and write each entry.

Every later line of the same child is `Ok` at once. The drain reads `HEAD` after the seal, so `HEAD` is at least as new as each line that the child holds.

| Case | Result |
|---|---|
| `giraph.docExtractor` is not set | `Permanent`: the line is skipped. |
| `HEAD` is unborn | `Ok`: nothing to extract. |
| The version request fails | `Transient`: the drain stops, the sealed file stays, the watcher backs off. |
| An extract answer has a `version` that differs from the probe | `Transient`: no entry, the line stays, the next child probes again. |
| One document fails | One log line and a failure marker. The work goes on. |
| The blob of one document cannot be read (a missing object of a partial clone, a corrupt object) | The same as a failed document: one log line and a failure marker. |
| One document is skipped (D2) | One log line, no marker. The work goes on. |
| A store write fails (disk full, permission) | `Transient` |
| Every document was tried | `Ok` |

The failure marker is the empty file `<fp>/<blob>.failed`. Its modification time is the failure time. The drain creates it, or sets its modification time to now when it exists. The rules:

- The drain skips a blob whose marker is less than `FAIL_TTL` old. `FAIL_TTL` must stay much longer than the drain deadline (1800 seconds).
- `giraph docs` ignores the markers. It deletes the marker of a blob when it writes the entry, and it writes the marker when the blob fails.
- A new fingerprint starts with no markers, because the markers are under `<fp>/`.
- The server counts the markers in `coverage.failed` (D9).

Progress argument. One extract takes at most 120 seconds and a drain child has 1800 seconds. So each child gives an entry or a marker to at least one new blob, or it ends its work. A blob with an entry or a fresh marker costs one `stat` and no extract. The tree has a finite number of documents, so a later child ends its work and deletes the sealed file. Later lines cost nothing, so a sealed file with many lines (for example after `rebase -i --root`) drains in the same child.

Without the marker this argument is false. A failed blob has no entry, so each child tries it again from line 1. One document that always times out can then use the full deadline of each child, and the sealed file stays for all time. The model mutant `m-nomark` shows this livelock. The mutant `m-headnomark` shows that the trigger alone does not remove it.

### D8. The link rule

`docs::links` owns the rule. It reads code nodes only through `GraphRead`, so it works on the overlay of the view.

Code kinds: `Class`, `Function`, `Method`, `Variable`, `Module`. A node of another kind is not a link target. So `File`, `Folder`, and the kinds `Section` and `Note` of `add-rationale-and-section-nodes` are out. The kinds `Table` and `View` of `add-schema-and-package-nodes` are in, because design documents often name tables. The change of the two that lands second adds them to the list. `Package` stays out, because package names are often common words.

Mention normalization. At query time, and not in the entry, `docs::links` changes each `::` to `.` and removes one trailing `()`. So `cache::FoldCache` and `FoldCache()` match `FoldCache`. The rule can change later with no new extraction.

Concept to nodes. For a normalized mention `m`, the candidate names are `m` and each suffix of `m` after a `.`. For `a.b.c` they are `a.b.c`, `b.c`, and `c`. For each candidate, one `find_nodes` with `Field::Name`, `Match::Exact`, the code kinds, no language filter, and `limit + 1`. The union, in node id order, is cut at `limit` per mention, with `truncated` per mention. This is the `callers` rule (`query::name_hit`) in the other direction.

Node to concepts. For node `n`, a concept matches when one of its normalized mentions `m` gives `name_hit(m, n.name)`. `docs::links` reuses `query::name_hit` through a `pub(crate)` wrapper over `&str`, so the rule has one owner. When the kind of `n` is not a code kind, `doc_links` returns an empty list and a `reason`. So the two directions agree.

The rule has no language filter, because a document has no language family.

### D9. The server side

`serve::docs::Tool` is always present in `Server`. It holds its caches behind one `Mutex`:

- `tree`: `(source_head, Arc<Vec<Doc>>)` for the newest `source_head`. A new head replaces it.
- `entries`: `BTreeMap<(fp, blob), (stamp, Arc<Entry>)>`. The stamp is the modification time and the size of the entry file. An entry is immutable, but a user can delete the store at any time. A new `giraph docs` run with the same fingerprint can then write other concepts at the same key. So each cache hit compares the stamp with the file, and a mismatch or a missing file reloads or drops the entry.
- `logged`: the `(fp, blob)` pairs of invalid entries that the tool logged. The tool logs each pair once per process.

The tool keeps in `entries` and `logged` only the fingerprints of `current` and the blobs of `tree`. It drops other keys when `current` or the head changes. So a long-lived server has bounded caches.

`call_once` runs the document side before `advance::read_at`. One call of a document tool:

1. Resolve the view and get `base.source_head`.
2. On the blocking pool: read `current`. No file gives `reason: "no document entries; run giraph docs"`.
3. On the blocking pool: get the document list of `source_head` (`GitTree::open`, then `documents`) from the cache, or build it.
4. On the blocking pool: `read_dir` of each listed `docs/v1/<fp>/` once. Load each blob of the view that is not in `entries`. For each blob, take the first listed fingerprint that has an entry. For `doc_links` with `concept`, resolve the concept key to its entry in the same blocking task, so no cache lock and no file read runs on an async worker.
5. `doc_search` filters the entries. It opens no read transaction and no overlay.
6. `doc_links` opens the read transaction and the overlay, and matches (D8) through the overlay.
7. Sort, cut at `limit`, add `coverage: {documents, extracted, stale, failed}`, and add `reason` when `extracted` is 0.

So `doc_search` works while the index is busy, and no tool holds the read transaction during `ls-tree -r`.

The working delta applies to the code side through the overlay. The document side uses the committed tree only: a document blob of the working tree has no entry.

`doc_search` matches `query` without ASCII case on `name` and `summary`. Order: the concepts whose `name` contains the query first, then the first path, `span`, and concept key. One concept at two paths gives one item, and `paths` lists the paths in byte order.

`doc_links` with `concept` accepts a key whose blob is not in the view. `paths` is then empty. The tool returns a tool error for a malformed key or a key with no entry.

Tool descriptions say that the concept text comes from an external extractor and is not checked.

`// ponytail:` the `node` direction scans all concepts of the view on each call, O(concepts). Add a mention index by last name segment if a profile shows the need.

### D10. The watcher drains the document queue

The open question "Does the watcher drain the document queue?" has the answer yes. `drain_loop` gets three parameters: the `queue::Files`, the child arguments, and the name of the deadline variable. The daemon starts one thread for `DOCS` in every build. It starts a second thread for `EMBED` only with the feature `embed`. Each thread runs at most one child, so a document drain and an embed drain can run at the same time.

The deadline of a document drain child is `GIRAPH_DOCS_DEADLINE_SECS`, 1800 seconds by default. At the deadline, the entries and markers written so far stay. The line stays, and the next child skips the documents that have an entry or a fresh marker. D7 gives the progress argument.

### D11. PDF and image conversion is in the extractor

The open question "Is PDF and image text conversion in giraph?" has the answer no. giraph sends the bytes and the media type. The extractor converts and reads them. giraph then needs no PDF or image library, and the default build stays small.

### D12. Commands

`giraph docs [--rev <rev>]`:

1. Open the graph repository (`marker::open`). A missing graph repository is an error.
2. Resolve `<rev>` (default `HEAD`) to a source commit. The command does not need a tag for it.
3. Read `giraph.docExtractor`. No key: print `no document extractor: set git config giraph.docExtractor` and exit 1.
4. Send the version request, compute `fp`, and update `current` (D4).
5. List the documents and drop those with an entry under `fp`. Print the warning line of D4 when `fp` is new.
6. Extract the rest one at a time, in path order. Write each entry, or the failure marker. The command ignores the markers (D7).
7. Print `extracted N, cached C, skipped S, failed F`. Exit 1 when `F > 0`, else exit 0.

A version change in an extract answer stops the run. The command prints `extractor version changed during the run; run giraph docs again` and exits 1.

`giraph docs --queue` is the drain (D7). It exits 0 when the queue is empty, when another drain runs, or when the lines are done. It exits 1 on a `Transient` stop.

`giraph docs` takes no graph lock and writes nothing in the graph repository except under `giraph/docs/`. Two `giraph docs` processes can extract the same blob at the same time. Both pay for the LLM call, and the first rename wins.

Discarded: one store lock for all writers. The drain lock is per worktree, but the store is per graph repository. A store lock would serialize all LLM calls of all worktrees for a rare duplicate.

### D13. No fingerprint change and the determinism rules

The engine fingerprint does not change: no extraction output of `gg-extract`, no delta byte, and no fold changes. `giraph index` output is the same with and without a document store.

Deterministic parts: the document list (path order), the entry bytes for one validated answer (D5), the tool output order (D9), and the link set (a pure function of the entry, the `current` list, and the fold). The entry bytes do not depend on the `serde_json` features (D5). The non-deterministic part is the extractor answer. The content key and the immutable entry contain it: after the first entry for `(fp, blob)`, all readers see the same bytes.

### D14. Security and trust boundaries

| Boundary | Rule |
|---|---|
| Git config to the process | Only the common config of the source repository names the command. Repository content cannot name it. |
| Repository content to the extractor | Paths and bytes go as JSON values on standard input, never on a command line. |
| Untrusted input to the extractor | After `git pull`, `post-merge` queues documents that other people wrote, and they go to the extractor with no user action. A document can hold prompt injection text. So the extractor must run with no tools and no side effects. `docs/document-ingest.md` states the same warning. giraph cannot enforce this rule. |
| Extractor output to the store | The output is not trusted. The size, the shape, and the limits are checked. The entry file name comes from giraph, not from the answer. |
| Store to the MCP client | The concept text is not trusted and can hold prompt injection text from a document. The tool descriptions say so. The server returns it as data. |
| Files | The store directories have mode 0700. Entries, markers, and temporary files have mode 0600. Every open uses `O_NOFOLLOW`. |
| Process tree | The extractor tree ends when the drain child or `giraph docs` ends (D3). No extractor runs with no owner. |
| Credentials | giraph holds none. The extractor reads its credential from its environment. |

## Data flow

```
git commit | merge | rewrite | branch checkout | watcher cycle with created commits
  -> docs::enqueue: giraph.docExtractor set? -> queue::append(DOCS, <HEAD sha>)   (a trigger)
  -> watcher drain thread (DOCS): queue::pending? -> child `giraph docs --queue`
       -> queue::drain(DOCS, Drainer)
            first line: version request -> fp -> update docs/v1/current (list, newest first)
                        GitTree::open(source, HEAD) -> domain::documents
                        -> drop docs with <fp>/<blob>.json or a fresh <fp>/<blob>.failed
                        -> each doc: skip LFS pointer or > 8 MiB
                                     extract::run (<= 120 s, <= 1 MiB, version check)
                                     -> entry::validate -> store::write (tmp/ O_EXCL, fsync, rename_noreplace)
                                     or failure marker
            later lines: Ok
MCP tools/call doc_search | doc_links
  -> Server::call_once: view -> source_head
  -> serve::docs::Tool: read current -> doc list of source_head -> read_dir + load new entries
  -> doc_search: filter                (no index read transaction)
  -> doc_links: read_at + overlay -> docs::links (GraphRead)
  -> sort -> cut -> JSON
```

## Seams

| Seam | Producer | Consumer | State owner | Failure, retry, timeout | Delivery | Concurrency, ordering | Verification |
|---|---|---|---|---|---|---|---|
| Producer to queue | `docs::enqueue` (hooks, watcher cycle) | `queue::drain` | `queue` (`docs.queue`) | append waits 1 s for the lock; a lost trigger waits for the next one | at most once per append; a line is a trigger | embed protocol, write order | embed `design.tla` (existing TLC log); `design.tla` `HeadCovers`; unit tests on `Files` |
| Drain to extractor | `docs::run::Drainer` | extractor command | `platform` (extractor tree) | 120 s, then end of the process tree; failure: log, marker | one request per run | one run at a time per drain; the tree ends with its owner | `design.tla` `NoOrphan`, `FpTruthful`; fake extractor tests |
| Drain to store | `docs::store` | `serve::docs`, `giraph docs` | `docs::store` | write error: `Transient`, the line stays | at least once per document; first rename wins | many writers; exclusive temporary files; atomic rename | `design.tla` `EntryStable`, `AllWritten`; stress test with two writers |
| Failure marker | `Drainer`, `giraph docs` | `Drainer`, `serve::docs` | `docs::store` | 24 h TTL; the manual command ignores it | last writer sets the time | advisory, no lock | `design.tla` `Drained`; livelock test |
| `current` list | `giraph docs`, `Drainer` | `serve::docs` | `docs::store` | missing: `reason` | last writer wins | rename that replaces | unit test |
| Store to server | `docs::store` | `serve::docs::Tool` | server cache (immutable entries) | bad entry: log once, treat as absent | read only | `Mutex` in one process; bounded keys | `design.tla` `CacheExact`; tool tests |
| Fold to links | `GraphRead` overlay | `docs::links` | the fold | no match: empty list | per query | per call | link rule unit tests; rename scenario |
| Watcher to drain child | `drain_loop(DOCS)` | `giraph docs --queue` | `supervise` | deadline 1800 s, backoff 1 s to 300 s | one child per queue | DOCS and EMBED in parallel | `design.tla` `Drained` (unbounded deadline kills); watcher integration test |

## Model checking

`design.tla` (revision 3, written by the design review) models these parts:

- the faithful queue files: `docs.queue`, the sealed file, and the line position of the running step;
- the hook append, the drain step, and a second writer (`giraph docs --rev`);
- the supervisor deadline with an unbounded number of deadline kills, other kills, and transient failures;
- blobs that always fail, extractor upgrades, and the extractor process group;
- a published entry that is not valid JSON, and the server entry cache.

The flags `FixMark`, `FixTree`, `FixVersion`, `FixExcl`, and `FixHead` are the review fixes of D7, D3, D3, D1, and D7. The model has no TTL expiry, because `FAIL_TTL` (24 h) is much longer than the deadline.

Properties:

- S1 `CacheExact`: the server cache never holds a value that the store does not hold.
- S2 `LineDoneCovered`: a line leaves the queue only after each of its documents has an entry, a failure in its last run, or a failure marker.
- S3 `EntryStable`: an entry never changes once it exists.
- S4 `FpTruthful`: the fingerprint of an entry names the extractor version that wrote it.
- S5 `NoOrphan`: no extractor process outlives the drain child that started it.
- S6 `HeadCovers`: a drain child reads a `HEAD` that covers each line that it holds.
- L1 `Drained`: every appended line leaves the queue, under weak fairness and unbounded deadline kills.
- L2 `AllWritten`: with no transient failure, every good document of the last commit gets a valid entry.

TLC 2.19 result on 2026-11-17 (SANY log `design.sany.log`):

| Config | Bounds | Result |
|---|---|---|
| `design.cfg` | NB=2, NL=2, Bad={1}, Budget=1, MaxKill=1, MaxFail=1, MaxUpgrade=1, all fixes | no error, 204,789 distinct states |
| `design-wide.cfg` | NB=3, NL=3, Budget=2, MaxUpgrade=0, all fixes | no error, 334,005 distinct states |
| `m-nomark.cfg` | the first design, no failure marker | `Drained` violated (deadline livelock lasso) |
| `m-headnomark.cfg` | `FixHead` without the marker | `Drained` violated |
| `m-notree.cfg` | no extractor tree kill | `NoOrphan` violated |
| `m-noversion.cfg` | no version in the extract answer | `FpTruthful` violated |
| `m-noexcl.cfg` | no exclusive create | `AllWritten` violated |
| `m-replace.cfg` | a rename that replaces | `EntryStable` violated |
| `m-unlinkfirst.cfg` | the sealed file goes before its lines are done | `LineDoneCovered` violated |

Each log is `<cfg>.tlc.log` beside its config.

The model is evidence about this finite abstraction. It does not prove the code. The tests in the test plan bind the code to the model.

## Composition with other changes

| Change | Shared code | Rule |
|---|---|---|
| `add-index-exclude-file` | the exclude predicate | Its `graph::domain::files(tree)` filters `tree.files()`, which holds only the blobs that a plugin can index. `.pdf`, `.png`, `.jpg`, `.svg`, and `.txt` are not in that set. So that change must expose `domain::Exclude::load(&dyn TreeView)` and `Exclude::matches(path)`. Then `documents(blobs, &Exclude)` calls them. When this change lands first, `documents` takes no exclude, and `add-index-exclude-file` adds the parameter. |
| `add-rationale-and-section-nodes` | the blob reader, the `.md` and `.rst` files, the kinds `Section` and `Note` | `get_text` and `docs::extract` read blob bytes with a size limit. The change that lands first adds `repo::read::blob(oid, max_bytes)`, and the other one uses it. `Section` and `Note` are not link targets (D8). This change adds no concept-to-section link. |
| `add-schema-and-package-nodes` | the code kinds of D8 | The change that lands second adds `Table` and `View` to the code kinds. `Package` stays out (D8). |
| `add-uninstall-command` | the state files | Its cleanup list must include `docs.queue`, `docs.queue.draining`, and `docs.lock` in `<git dir>/giraph`. It must say whether it unsets `giraph.docExtractor`. Its command help must say that `--delete-graph` deletes the document store with the graph common directory. |
| `add-multi-repo-graph` | `serve` tools and the `repo` argument | The concept key names no repository. A fan-out of `doc_search` must keep `repo` on each item and remove duplicates only within one repository. It must send a `doc_links` concept key only to the server of its repository. |
| `add-http-mcp-transport` | the long-lived server | The caches of D9 are bounded. The concept text reaches network clients, and the warning in the tool descriptions covers it. |
| `add-agent-install` | the skill file | Its question-to-tool map adds "which document explains X" to `doc_search` and "which code does this note describe" to `doc_links`. |
| `add-cli-queries`, `add-ranked-query`, `add-work-memory`, `add-graph-exports`, `add-orientation-report`, `add-community-detection`, `add-hub-and-cycle-analysis`, `add-shortest-path-tool`, `add-branch-impact-tool` | tool list in `serve/tools.rs`, `main.rs` | Text edits only. `giraph docs` does not clash with a new command name. The document tools stay read-only on the graph and on the document store. |
| Every change that touches `embed/queue.rs` | the move to `crate::queue` | No such in-flight change exists. Land the move first, as task 2.0. |

## Error cases

| Case | Behaviour |
|---|---|
| No `giraph.docExtractor`, `giraph docs` | Prints the message, exit 1. |
| No `giraph.docExtractor`, `giraph docs --queue` with lines | Each line skipped with one log line, exit 0. |
| Version request fails | `giraph docs`: exit 1, nothing extracted. Drain: `Transient`, sealed file kept. |
| Version in an extract answer differs from the probe | `giraph docs`: message, exit 1. Drain: `Transient`, no entry. |
| Document over 8 MiB, or a Git LFS pointer | No request, one log line, counted as skipped. |
| Extractor exit status not 0, timeout, output over 1 MiB, bad JSON, limit broken | No entry, a failure marker, one log line with the standard error tail, the next document. |
| A fresh failure marker, drain | The drain skips the document. |
| A fresh failure marker, `giraph docs` | The command tries the document again. |
| `AlreadyExists` on the temporary file | The writer takes the next `n`. |
| `AlreadyExists` on rename | Done: another writer wrote the entry. |
| Store write error | `giraph docs`: exit 1. Drain: `Transient`. |
| Entry file does not match its name, or bad JSON | The reader logs one line once per process and treats it as absent. The next `giraph docs` does not rewrite it, because a rename with no replace fails. The user deletes the file. |
| No `current` | Tools return an empty list and `reason`. |
| `current` lists fingerprints with no entries for the view | Empty list, `coverage.extracted` 0, and `reason`. |
| Malformed concept key | Tool error. |
| `node` id not in the view | Tool error that names the id, as `callers` does. |
| `node` of a kind that is not a code kind | Empty list and `reason`. |
| Drain child killed while the extractor runs | The handler kills the extractor group (Unix); the job ends it (Windows). |

## Test plan

Unit tests (no git):

- `domain`: the extension table with `.markdown` and `.jpeg`, ASCII case, the mode rule, the 8 MiB limit, the LFS pointer header.
- `entry`: each concept limit at the bound and one above; the sort order; the removal of identical concepts before the index; byte-identical output for two answers with the same concepts in a different order; the field order.
- fingerprint: a change of the command line or of the version gives a new `fp`; equal input gives the same `fp`.
- `current`: a new `fp` goes first; a known `fp` moves to the front; the list keeps 4 lines.
- `links`: candidate names of `a.b.c`; the normalization of `::` and `()`; `name_hit` in both directions; kind filter (`File`, `Folder` out); a mention that matches more than `limit` nodes sets `truncated`.
- base64 against the RFC 4648 test vectors.
- `queue` with `Files`: the existing tests run once for `EMBED` and once for `DOCS`; the log prefix names the instance.
- `store`: a stale `tmp/<pid>-<n>` file makes the writer take the next `n`, and the entry is valid.

Integration tests with a fake extractor (a shell script that returns fixed JSON, `tests/` helper):

- `giraph docs` writes one entry per document; a second run sends only the version request (the fake counts requests in a file).
- The same blob in two commits gives one extract request.
- Exit 1 for one document: no entry, a marker, exit 1, the other entries written; the next `giraph docs` retries it and deletes the marker on success.
- A sleep over the limit: the run ends within 120 s plus the grace, and no child process is left.
- Output of 2 MiB: refused, and the log line holds the standard error tail.
- A version change between the probe and the extract: no entry, exit 1.
- A Git LFS pointer and a 9 MiB document: skipped, exit 0.
- No `giraph.docExtractor`: the message and exit 1.
- `giraph index` output is byte-identical before and after `giraph docs`.
- Hook: with the key, `post-commit` appends one line and ends within its deadline; without the key, no `docs.queue`; a rebase of three commits appends one line; a branch checkout appends one line.
- Watcher: a commit with a new Markdown file gets an entry within 10 s; a `reset --hard` to a commit with no graph commit appends a trigger; a deadline kill keeps the entries and the line.
- Livelock: the fake sleeps past 120 s for one document, the queue holds 20 lines, and the deadline is 300 s. The queue drains.
- Orphan: the deadline kills the drain child while the fake sleeps. No extractor process is left.
- Two `giraph docs` processes on the same commit: every entry is complete, and no temporary file is left after both end.

MCP tests:

- Both tools are listed with no extractor and return `reason`.
- `doc_links` with the id of `FoldCache` returns the concept with `docs/design.md` and its span.
- `doc_links` with the id of a `File` node returns an empty list and `reason`.
- The rename scenario: no node for `parse_config` after the rename.
- An uncommitted edit of a document does not change `doc_search`.
- An extractor upgrade: the tools return the old entries, and `coverage.stale` counts them.
- `doc_search` returns results while the index store reports busy.
- The result is byte-identical on the `memory` and `sqlite` index stores.

## Files to touch

| File | Change |
|---|---|
| `crates/giraph/src/queue.rs` (new, moved from `embed/queue.rs`) | `Files` with `name`, `EMBED`, `DOCS`, `Step`, neutral messages |
| `crates/giraph/src/embed/queue.rs` | deleted |
| `crates/giraph/src/embed/mod.rs`, `embed/run.rs`, `main.rs` | pass `&queue::EMBED`; `Step`; `Drained::Done { done, .. }` |
| `crates/giraph/src/docs/mod.rs` (new) | module note, `enqueue`, key constants |
| `crates/giraph/src/docs/domain.rs` (new) | D2 |
| `crates/giraph/src/docs/extract.rs` (new) | D3, base64, fingerprint (D4) |
| `crates/giraph/src/docs/entry.rs` (new) | D5, validation |
| `crates/giraph/src/docs/store.rs` (new) | D1, `current`, failure markers |
| `crates/giraph/src/docs/links.rs` (new) | D8 |
| `crates/giraph/src/docs/run.rs` (new) | `giraph docs`, `Drainer` (D7, D12) |
| `crates/giraph/src/repo/tree.rs` | `GitTree::blobs` |
| `crates/giraph/src/repo/read.rs` | `blob(oid, max_bytes)`, unless `add-rationale-and-section-nodes` added it |
| `crates/giraph/src/platform/{mod,unix,windows}.rs` | `WorkerTree::spawn_extractor`, pipe accessor, `create_private`, the extractor group atomic, the `SIGTERM` and `SIGINT` handler, the kill in `watch_supervisor`, `raw_arg` on Windows |
| `crates/giraph/src/query/mod.rs` | `pub(crate)` name rule over `&str` |
| `crates/giraph/src/serve/docs.rs` (new), `serve/mod.rs` | D9, the tool list, the call order in `call_once` |
| `crates/giraph/src/hook.rs` | `docs::enqueue`, also for `post-checkout` with flag 1 |
| `crates/giraph/src/watch/mod.rs` | `docs::enqueue` in `cycle` when `created` is not empty |
| `crates/giraph/src/watch/daemon.rs` | `drain_loop` parameters, DOCS thread (D10) |
| `crates/giraph/src/main.rs`, `lib.rs` | `docs` command, `pub mod docs`, `pub mod queue` |
| `README.md`, `docs/cli.md`, `docs/mcp-server.md`, `docs/document-ingest.md` (new) | user docs, the extractor warnings of D4 and D14 |

## Risks / Trade-offs

- LLM cost: the first trigger after a user sets the key extracts every document of the tree. The extractor owns cost control. `giraph docs` prints the counts. `docs/document-ingest.md` warns about it.
- A document that always fails costs one extractor run per 24 hours in the drain, and one per manual `giraph docs` run.
- A version string that changes on each probe extracts the tree again in each drain child (D4).
- Duplicate LLM calls are possible when two writers race (D12).
- The `node` direction of `doc_links` is a linear scan (D9).
- A trigger that a lost append drops waits for the next trigger. `giraph docs` covers the gap.
- A short mention such as `run` matches many nodes. The limit per mention and `truncated` bound it, and `strength` `unproven` marks it.

## Open questions

The proposal questions have answers in D10 (the watcher drains the queue) and D11 (the extractor converts PDF and image files). This design has no open question.

## Review outcome

The design review ran on 2026-11-17. TLA+ result: `openspec/changes/add-document-ingest/design.tla` (revision 3). SANY parses it with no error. TLC 2.19 finds no error for `design.cfg` (204,789 distinct states) and `design-wide.cfg` (334,005 distinct states). Each mutant fails with its expected violation (see "Model checking").

| # | Severity | Finding | Outcome |
|---|---|---|---|
| 1 | blocker | The D10 progress argument is false: a document that always fails makes the drain livelock (`m-nomark`). | Fixed: failure marker with a 24 h TTL (D1, D7, D10, D12), `coverage.failed` (D9), livelock test. |
| 2 | major | On Unix the extractor outlives a killed drain child (`m-notree`). | Fixed: `platform` owns the extractor tree; `SIGTERM` and `SIGINT` handler, kill in `watch_supervisor` (D3), orphan test. |
| 3 | major | A reused temporary file name publishes a torn entry; old temporary files stay for all time (`m-noexcl`). | Fixed: exclusive create, `tmp/` for all fingerprints, `ErrorKind::AlreadyExists` (D1). |
| 4 | major | Lines per target commit have no reader, grow the cost, and miss heads that no commit hook reports. | Fixed: the line is a trigger for `HEAD` (D7); `post-checkout` with flag 1 and the watcher cycle append; the case "line not a commit" is gone. |
| 5 | major | `current` changes before the new entries exist, so an upgrade gives zero coverage. | Fixed: `current` is a list of 4 fingerprints, newest first; `coverage.stale`; warning line (D4, D9, D12). |
| 6 | minor | The fingerprint can name the wrong extractor version (`m-noversion`). | Fixed: the extract answer carries `version`; a change is `Transient` (D3, D7, D12). |
| 7 | minor | The `preserve_order` premise is false. | Fixed: `#[derive(Serialize)]` structs; Context corrected (D5, D13). |
| 8 | minor | The queue move needs a log name and neutral messages; the re-export cannot work. | Fixed: `Files::name`, neutral messages, no re-export, callers move in task 2.0 (D6). |
| 9 | minor | The extractor gets `GIRAPH_SUPERVISOR_PID`, has no working directory, and Windows quoting breaks. | Fixed: `spawn_extractor`, worktree top, `raw_arg` (D3). |
| 10 | minor | One blocking read cannot enforce the time limit; standard error has no size limit. | Fixed: reader thread, `recv_timeout`, 4 KiB standard error tail (D3). |
| 11 | minor | LFS pointers and large documents count as failures. | Fixed: both are `skipped`, exit status 0, no marker (D2, D12). |
| 12 | minor | The kind filter applies in one direction only; `::` and `()` mentions link to nothing. | Fixed: non-code kind gives an empty list and `reason`; query-time normalization (D8). |
| 13 | minor | The server opens the read transaction before the document side, and its caches have no bound. | Fixed: document side before `read_at`, overlay only for `doc_links`, bounded caches, log once (D9). |
| 14 | minor | Untrusted repository content reaches an extractor that can have tools. | Fixed: new D14 row and the warning in `docs/document-ingest.md`. |
| 15 | minor | `paths` order, duplicate concepts, the sort key, and `.jpeg` and `.markdown` are not specified. | Fixed: byte order, first path as sort key, removal of identical concepts, two new extensions (D2, D5, D9). |
| C1 | cross-change | `add-index-exclude-file` gives no predicate for non-plugin blobs. | Recorded: that change must expose `Exclude::load` and `Exclude::matches` (Composition). |
| C2 | cross-change | Two blob readers with size limits. | Recorded: one owner, `repo::read::blob(oid, max_bytes)`, added by the first change to land. |
| C3 | cross-change | `Table`, `View`, and `Package` kinds. | Recorded: the second change adds `Table` and `View`. `Package` is dismissed: package names are often common words, so the link noise is high. |
| C4 | cross-change | Uninstall, multi-repo, HTTP transport, and agent-install rules. | Recorded in "Composition with other changes". Those changes own the edits. |
| C5 | cross-change | The other changes have only text edits in `serve/tools.rs` and `main.rs`. | No change needed. |

No finding is dismissed except the `Package` part of C3.

## Implementation notes

The implementation follows the decisions above. These points differ from the text, or add a decision that the text left open.

| # | Point | Decision | Reason |
|---|---|---|---|
| I1 | Store writes and the graph lock (D12) | Each store write (`current`, an entry, a failure marker, the `tmp/` sweep) takes the graph lock through `GraphRepo::lock_named` and reads `giraph.graphRepo` again. A gone key writes nothing: `giraph docs` exits with status 1, and the drain skips the line. The lock covers the file write only, never an extractor run. A busy lock is not a store failure: the writer logs one line per 30-second wait and waits again. So a paid extractor answer stays in memory until the lock is free, the drain deadline, or a signal. Only a gone key drops an answer. | `add-uninstall-command` merged after this design. Its rule "Hook worker key check" binds every writer of the graph repository after `init`, and the store is inside the graph repository. The short span keeps D12: no store lock serializes the LLM calls. |
| I2 | The `SIGTERM`, `SIGINT`, `SIGHUP`, and `SIGQUIT` handler (D3) | `giraph docs` installs it in both forms (`--rev` and `--queue`) through `platform::end_extractor_on_signals`. `worker_init` does not install it. | The hook worker and the embed drain also call `worker_init`. They keep the default signal action, so their behavior does not change. The drain child is `giraph docs --queue`, so it has the handler. |
| I3 | The hook-time document append | `hook::worker` calls `docs::enqueue` only after `sync::run` returned, and `Synced::KeyGone` returns before it. So the append follows the key rule of `add-uninstall-command`. | The rule "Hook worker key check". |
| I4 | `giraph.docExtractor` and `giraph uninstall` | `uninstall` keeps the key. The docs list the document queue files as state files to delete by hand. `--delete-graph` deletes the store with the graph repository. | It is a key of the user, as `giraph.indexUrl` is. |
| I5 | `repo::read::blob` | `repo::read::blob(cat, oid, max_bytes) -> Limited` takes a `CatFile`. `GitTree::blob_limited(oid, max_bytes)` calls it with the batch of the tree. `Limited::Over(size)` holds no byte of the body. Over the limit, `read::blob` reads no byte of the body: it ends the batch, and the next read starts a new one. So an 8 MiB limit also bounds the bytes that one run reads for an oversized document. `read::blob` owns the batch slot, so the "end the batch" rule has one owner. | The batch of the tree serves many documents with one `cat-file` child. `add-rationale-and-section-nodes` reads through `GitTree::blob` and does not need this function. |
| I6 | The exclude predicate | `docs::tree_documents(source, sha)` is the one place that applies `domain::documents` to a commit. `giraph docs`, the drain, and `serve::docs` call it. `add-index-exclude-file` adds the `Exclude` parameter of `documents` there. | One owner of the domain at merge time. |
| I7 | Link kinds (D8) | `Table` and `View` are link targets. | `add-schema-and-package-nodes` merged first. |
| I8 | The view block of the document tools | A `doc_search` result has `view: {source_head}` only. A `doc_links` result goes through `call_once` and has the full view block (`graph_rev` and the fold fingerprint). | `doc_search` opens no read transaction, so it has no fold fingerprint for the full block. `doc_links` reads the fold, so the full block is correct for it. |
| I11 | The "extractor configured" rule (D7, D12) | `docs::extractor_line` is the one owner: a missing or blank `giraph.docExtractor` is no extractor. `docs::enqueue`, `giraph docs`, and the drain call it. | Two rules let a blank key queue a line from each hook that each drain child then skipped. |
| I9 | Test seam | `GIRAPH_DOCS_TIMEOUT_MS` (feature `test-seams` only) replaces the 120-second limit. | The livelock, hang, and orphan tests then run in seconds. |
| I10 | The queue tests | The protocol tests run once per instance through a macro. A test drain retries a `Busy` answer for 2 seconds. | A child that another test forks holds a copy of the lock file until its `exec`. |

Test plan items with no test: the supervisor-death kill in `watch_supervisor` (the code is the same call as the handler), `doc_search` while the index store reports busy (the tool has no read transaction by construction), the byte-identical result on the `memory` and `sqlite` stores, and the Windows extractor path (`raw_arg` and the job). The Windows code has no local test run. `cargo xwin clippy --target x86_64-pc-windows-msvc` compiles it on macOS, and the Windows CI job runs its tests.

## Pre-merge review

The pre-merge review ran on 2026-11-18 over `git diff main...gf/add-document-ingest`.

| # | Severity | Finding | Outcome |
|---|---|---|---|
| 1 | major | A blob read error was a store failure (`Transient`). The drain stopped at the same blob in each child, so the sealed file never drained (outside `design.tla`, breaks L1 `Drained`). | Fixed: a read error is a document failure with a marker (D7 table). Test `an_unreadable_blob_gets_a_marker_and_the_drain_goes_on` deletes the loose object of one blob. It failed before the fix. |
| 2 | minor | A 30-second lock timeout dropped a paid extractor answer. | Fixed: `Work::locked` waits again on `LockTimeout` and drops an answer only on a gone key (I1). No test: a test must hold the graph lock for more than 30 seconds. |
| 3 | minor | Two owners of "extractor configured": a blank key queued lines that each drain then skipped. | Fixed: `docs::extractor_line` is the one owner (I11). The hook test checks a blank key. It failed before the fix. |
| 4 | minor | `doc_links` with `concept` took the cache `Mutex` and read a file on an async worker. | Fixed: `Tool::snapshot` resolves the concept key in its blocking task (D9 step 4). `links` gets the resolved entry from the snapshot. |
| 5 | minor | After a store delete and a new run, the server cache served the old concepts. The model has no store deletion. | Fixed: each cache hit compares the stamp (modification time and size) of the entry file (D9). Unit test `a_cached_entry_is_reloaded_after_the_store_is_deleted_and_written_again`. S1 `CacheExact` holds again for a store with deletion, because a deleted or replaced file never gives a cache hit. |
| 6 | minor | Spec scenarios and test plan items had no test or a weak test. | Fixed: (1) the rebase test installs only `post-rewrite` and checks one line, and a comment names the lines of the other hooks; (2) `the_watcher_queues_a_head_that_no_hook_reports` (`reset --hard`); (3) `a_deleted_store_is_extracted_again`; (4) `the_drain_skips_lines_without_the_key_and_keeps_them_when_the_version_request_fails`; (5) unit test `doc_search_puts_name_hits_first`; (6) unit test `nodes_of_cuts_at_the_limit_and_sets_truncated`; (7) the kill test runs a second drain and checks the entries and the extract count. |
| 7 | minor | An oversized blob was streamed in full through `cat-file` on each run. | Fixed: `read::blob` owns the batch slot and ends the batch over the limit, with no read of the body (I5). The existing skip test reads a document after the 9 MiB blob, so it checks the new batch. Discarded: `ls-tree -l`, because it adds an object lookup per blob to every graph build. Discarded: `--batch-command`, because it needs git 2.36 and giraph supports git 2.31. |
| 8 | minor | `SIGHUP` of a closed terminal left the extractor with no owner. | Fixed: the handler also covers `SIGHUP` and `SIGQUIT` (D3, I2). |
| 9 | minor | I8 was wrong for `doc_links`; task 5.1 was open; the Windows code was not compiled. | Fixed: I8 corrected, I11 added for the gate. Task 5.1 is ticked: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, and `cargo test --workspace` pass on macOS. `cargo xwin clippy --target x86_64-pc-windows-msvc --workspace --all-targets -D warnings` passes for the Windows code. |
