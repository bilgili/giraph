# Changelog

This file lists all notable changes to giraph.
The format follows [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/).
The project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [2.1.0] - 2026-11-28

### Added

- Serve the skill `giraph` from `giraph mcp` through the MCP Skills extension (OpenSpec change `add-mcp-served-skill`). The server declares `io.modelcontextprotocol/skills`, answers `skills/list` and `skills/get` with the one skill `skill://giraph/SKILL.md`, and serves its bytes through `resources/read`, with the SHA-256 digest and the size in the entry. The bytes equal the `SKILL.md` that `giraph agent install` writes. Claude Code v2.1.331 and later loads the skill as `giraph:giraph`. `giraph agent install` does not change. See `docs/mcp-server.md`, section "Skill".

### Changed

- The specification and `docs/mcp-server.md` now state the error of a `resources/read` of an unknown URI for each protocol version: `-32602` at `2026-07-28` and later, `-32002` before. The MCP library already gave these errors, so the behavior does not change.

## [2.0.1] - 2026-11-21

### Changed

- Replace the host names, the network address, and the runner names in the documentation and in the changelog links with placeholders. The code and the behavior do not change.

## [2.0.0] - 2026-11-18

### Added

- Add the command `giraph report [--rev <rev>] [-o <file>]` and the MCP tool `graph_report` (OpenSpec change `add-orientation-report`). Both give one Markdown page that maps the repository: the source commit, the node and edge counts for each kind, the `CALLS` share of `CALLS` and `USAGE` edges, the languages, the top 10 hubs, the first 5 import cycles, the first 10 communities, the first 5 bridges, and up to 7 suggested questions that each name the tool to call. The page has at most 16,000 bytes, and the same graph commit gives the same page. The tool reads the committed graph only (`view.working` is `ignored`) and keeps the page in the memo of the communities. The server lists the resources `giraph://report` and `giraph://report/<name>`. The helper `sync::graph_of_rev` is now the one owner of the revision steps of `export`, `report`, and `history`.
- Add workspaces (OpenSpec change `add-multi-repo-graph`). `giraph mcp --workspace <file>` serves many source repositories from one server. The TOML file lists each repository with `name`, `path`, and `depends_on`. Each repository keeps its own graph repository, tags, view, index store slot, and working overlay. Each tool takes the argument `repo`. `graph_status` and `search_nodes` take `repo: "*"` and give one part per repository in `repos`, with a `view` map. `callers` and `impact` take `dependents: true` with `include_unproven: true`: they also give the unproven links from the repositories that depend on `repo`, along declared dependencies only. An `impact` walk crosses many repositories and gives each node its smallest depth. `graph_report` takes `repo` too, and the server lists `giraph://report/<repo>` for each repository. Without `--workspace`, the tools and the results do not change. See `docs/workspace.md`.
- Add the MCP tools `communities`, `get_community`, and `bridges` (OpenSpec change `add-community-detection`). `communities` lists the parts of the code: groups of `Class`, `Function`, `Method`, and `Variable` nodes, found by a local search for high modularity over the resolved `CALLS`, `INHERITS`, `IMPLEMENTS`, and `READS` edges. Each item is `{id, label, size, cohesion}`. The search visits the nodes in id order and makes no random choice, so the same graph commit gives the same bytes on every platform. The `id` is the lowest member node id, and the `label` is the common qualified-name prefix of the members. `get_community` gives the members and the internal edges of one community. `bridges` lists the edges between two communities, a single edge between two large parts first. The three tools use the committed graph only: their `view` block has the new `working` value `ignored`. The server keeps the communities of one graph commit in memory and computes them at most once at a time. See `docs/mcp-server.md`, section "Communities".
- Add the exclude file `.giraphignore` (OpenSpec change `add-index-exclude-file`). It is a file at the root of the source tree with patterns in the gitignore syntax. A path that the patterns exclude gets no node, and no resolver proves an edge into it. A `!` pattern cannot re-include a file below an excluded folder, as in git. The match is case-sensitive. giraph reads the file from the indexed commit, and the watcher reads the working copy. A commit that changes the file removes the nodes of the newly excluded paths and adds the nodes of the newly included paths. The engine fingerprint changes once (`pass domain v1`), so the next delta rebuilds every partition. See `docs/cli.md`, section "The file .giraphignore".
- Add the node kinds `Section` and `Note`, and the edge kind `ANNOTATES` (OpenSpec change `add-rationale-and-section-nodes`). Each named heading of a Markdown or RST (reStructuredText) file gives a `Section` node. Its qualified name is the heading path, for example `README.Install.With-uv`. A section has a `CONTAINS` edge to each direct sub-section. A comment line that starts with `NOTE:`, `WHY:`, `SAFETY:`, or `HACK:`, or a comment that names `ADR-<digits>`, gives a `Note` node. Adjacent comment lines make one comment group, and the note span is the span of that group. The `ANNOTATES` edge goes to the definition that begins the next statement on the line after the comment, else to the innermost definition that holds the comment. A blank line after the comment, or a Rust inner doc comment (`//!`), skips the first rule. A `TODO:` comment gives no note. A node stores no comment text.
- Add the MCP tool `get_text`. It returns the source lines of the span of one node, up to `max_chars` characters (default 8,000, at most 64,000). It reads the working tree file when the working delta changed the file, else the blob at `graph_source`. When the bytes do not match the `File` node of the view, it returns a retry error and no text. See `docs/mcp-server.md`, section "Node text".
- Add document ingest (OpenSpec change `add-document-ingest`). `giraph docs [--rev <rev>]` sends each committed document (`.md`, `.markdown`, `.mdx`, `.rst`, `.txt`, `.pdf`, `.png`, `.jpg`, `.jpeg`, `.svg`) to the command of the git config key `giraph.docExtractor`, one JSON request per process. It stores the concepts in `<graph common dir>/giraph/docs/v1/`. The graph, the deltas, the tags, and the engine fingerprint do not change. With the key set, the hooks and the watcher cycle append a trigger line to `docs.queue`, and the watcher runs `giraph docs --queue` in every build (`GIRAPH_DOCS_DEADLINE_SECS`, default 1800). A failed document gets a failure marker, and the drain skips it for 24 hours. See `docs/document-ingest.md`.
- Add the MCP tools `doc_search` and `doc_links`. `doc_search` finds concepts by their name or summary. `doc_links` gives the concepts that mention a node, or the nodes that the mentions of a concept name, always with the strength `unproven`. Both tools are in every build, and with no document store they give an empty list and `reason`.
- `giraph uninstall` keeps `giraph.docExtractor`. `--delete-graph` deletes the document store with the graph repository.
- Add the MCP tool `hubs`. It ranks the nodes by their count of resolved `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS` edges, in the `direction` `in`, `out`, or `both`. `kinds` and `path` filter the nodes. A `USAGE` edge, a `TYPE_REF` edge, and an edge from a node to itself do not count.
- Add the MCP tool `cycles`. It lists the dependency cycles: files that import each other (`level: "file"`) or symbols that call each other (`level: "symbol"`). Both tools answer from the view with the working overlay. The module `graph::analysis` and the loader `query::analysis::load` give the same input to later analysis tools.
- Add `giraph export <format>` with the formats `json`, `graphml`, `cypher`, `mermaid`, and `html`. The options are `--rev`, `-o`, `--path`, `--kinds`, and `--node`. Each format keeps the strength of an edge: `CALLS` and `READS` are `proven`, `USAGE` is `unproven`, and the other kinds have no strength. The same fold and the same options give the same bytes. The `html` page works offline and shows one node for each folder above 5,000 nodes. The command refuses an `-o` path inside the graph repository, and writes the file through a unique temporary file. `giraph search` with no text now exits with status 2 (it was 1).
- Add the MCP tool `path`. It gives the shortest path from the node `from` to the node `to` (node ids): the nodes in path order and the hops with their `strength`, `reverse`, and `to_name`. `weakest` is the weakest strength on the path. The search is breadth first over `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS` edges (`kinds` changes that). Among the shortest paths, it picks the one with the fewest unproven hops, and then the lowest node ids, so the same graph gives the same path. `directed: false` also follows edges backward. `include_unproven` also steps over `USAGE` edges by the name rule of `callers`. `max_hops` is 6 by default and 8 at most. The search admits at most 10,000 nodes. When a limit cuts the search, `truncated` is true.
- Add the MCP tool `query`. It answers a question in plain words, such as "how does the watcher stop", with a small subgraph. It scores the functions, methods, classes, and variables by the words of the question, walks the proven `CALLS`, `READS`, `INHERITS`, and `IMPLEMENTS` edges of the best 5 nodes, and stops at a token `budget` (default 2,000, at most 8,000). `depth` (default 2) and `mode` (`bfs` or `dfs`) set the walk. The tool needs no exact name and no feature `embed`. With `embed` and a vector store, the top 3 hits of `semantic_search` are also seeds once the model is loaded. See `docs/mcp-server.md`.
- The benchmark answers the question type `semantic` with one `query` call when the `giraph` binary has no `semantic_search` tool.
- Add the MCP tools `record_finding` and `findings` (OpenSpec change `add-work-memory`). An agent records the outcome of a lead (`useful`, `dead_end`, or `corrected`) for one to 20 node ids. A later session reads the findings, newest first, with `stale: true` for a node id that the view does not have. `get_node` adds the field `findings` with the count per outcome. The server appends one JSON line per finding to `<git dir>/giraph/findings.jsonl` of the source worktree. The file is local, and `giraph push` does not send it. Only `giraph mcp` on standard input and output lists `record_finding`. This is the only write of the server beside its index store. See `docs/mcp-server.md`, section "Findings".
- Add the command `giraph q <tool> [<key>=<value>]... [--json <object>] [--format json|text]`. It runs one tool of the MCP server in the same process, with the same argument check, view rule, working overlay, deadline, and limits. `--format text` prints one line per hit for `search_nodes`, `callers`, `callees`, and `impact`. Exit status: 0 for a result, 3 for no match, 1 for a tool error, and 2 for a usage error. `giraph q --list` prints the tools and their arguments. See `docs/cli.md`, section "q".
- Add `giraph agent install` and `giraph agent uninstall`. The command writes the MCP entry, the skill `giraph/SKILL.md`, and a block between `<!-- giraph:begin -->` and `<!-- giraph:end -->` for the platforms `claude`, `codex`, `cursor`, and `agents`, in project scope or user scope. A second run changes no byte, and the uninstall restores the files. `--nudge` adds a Claude Code `PreToolUse` hook on `Grep` and `Glob` that prints at most 3 reminders for each session and never blocks a tool. The command needs no graph repository. See `docs/cli.md`, section "agent".
- Add the command `giraph uninstall [--delete-graph] [--delete-notes] [--force]`. It stops the watcher of each worktree, removes the giraph line from the hook files, and unsets `giraph.graphRepo`. It keeps every other hook line. It deletes a hook file only when `giraph install` created it. `--delete-graph` deletes the graph repository and its graph worktrees after a check that the directory holds only giraph content. `--delete-notes` deletes the notes refs. A second run prints `nothing left to uninstall` and exits with status 0. See `docs/cli.md`, section "uninstall".
- `giraph install` records each hook file that it creates in `<common git dir>/giraph/installed-hooks`. A hook file from an older version has no record, so `giraph uninstall` keeps it with only its shebang line.
- Add the Windows target `x86_64-pc-windows-msvc`. The release now has a package `giraph-<version>-x86_64-pc-windows-msvc.tar.gz` with `giraph.exe`. The package needs Windows 10 version 1803 or newer, and Git for Windows 2.31 or newer. The feature `embed` is not available on Windows.
- Build the Windows package on Linux with `cargo-xwin`. The continuous integration (CI) pipeline runs the unit tests of the `giraph` library under Wine. The smoke test checks the header and the imports of `giraph.exe`, and runs `giraph.exe --version` under Wine.
- Add `watch.pid` in the state directory. The watcher writes its process id (pid) there after it takes `watch.lock`.
- The GitLab release now has seven files: three archives, three checksum files, and `SHA256SUMS`.
- Add a wheel for the Windows target, `giraph-<version>-py3-none-win_amd64.whl`. `uv tool install giraph --default-index giraph=<URL>` now installs `giraph.exe` on Windows too. The PyPI registry of the project holds three wheels for each version, one for each package. The README, section "With uv", shows the PowerShell form of the credentials and `uv tool update-shell`.
- On Windows, stop `giraph watch` and the query server before `uv tool upgrade giraph`. Windows locks a running exe, so the upgrade fails while one of them runs. Windows on ARM64 with an ARM64 Python gets no wheel. Use an x86_64 Python or the archive.
- `callers`, `callees`, and `impact` take a node reference in place of `id`: `qn` with the optional `file`, `kind` (a node kind), and `line` (the first line of the node), or `file` with `kind: "Module"` or `kind: "File"`. A `qn` matches exactly, or else as a suffix after a `.`. With `file`, the name of a `brief` hit inside that file also matches. A reference that names no node or more than one node is a tool error; the error lists up to 10 candidates. `id` is no longer a required argument of these tools. `get_node` with `qn` accepts `line`.
- `search_nodes`, `callers`, `callees`, and `impact` accept `shape: "brief"`: `groups` of `{file, hits}`, each hit as `[name inside the file, first line, ...]`, with no node ids. See `docs/mcp-server.md`, section "The brief shape".
- `search_nodes` gives `total`, the number of matches (the count stops at 10,000), when `limit` cuts the list. `include_data: true` keeps the nodes of data files.
- In the `edges` shape of `file_graph`, an item of `out_edges` whose target is a node has `to_file`, and an item of `in_edges` has `from_file`.
- The `history` result has `commits`: the subject (at most 72 characters) and the committer date of each commit of the page.
- JavaScript files get proven calls. A call through `import` or `require` is a `CALLS` edge when one definition is the target. The `IMPORTS` edge of a relative `require` goes to the Module node of the file. The resolver reads CommonJS exports (`module.exports`, `exports.a`). A TypeScript file can import a JavaScript file. When `util.ts` and `util.js` both exist, `./util` and `./util.js` still resolve to `util.ts`. A `require` binds a name only in a top-level declaration. A JavaScript file never resolves to a `.d.ts` file.
- Add the MCP (Model Context Protocol) tool `branch_impact`. It compares the merge base of `base` (default `main`) and `head` (default `HEAD`) with `head`, by the rules of `commit_changes`. It then lists the files or symbols of `base` that reach a changed or removed node through `CALLS`, `INHERITS`, `IMPLEMENTS`, `IMPORTS`, and `READS` edges. It reads only the source repository and the graph repository, and needs no forge API (application programming interface).
- Add the edge kind `READS`. In a Python file, a function, a method, or a class reads a module-level variable. The resolver must prove exactly one `Variable` node for the name. A read in a comparison, an operand, a call argument, a default argument, and a dotted name (`config.LIMIT`) counts. A read through an import counts. A read in a class body looks in the class first. A parameter default, a decorator, and a class base read in the scope around the definition. The edge comes from the definition that holds the read, also for a property getter and setter of one name. A name that the function binds gives no edge. One function gives one edge for one variable. `impact` with `kinds: ["READS"]` and `depth: 1` lists the readers of a constant. The default kinds of `impact` do not include `READS`. `file_graph` accepts `READS` in `edge_kinds`. A `READS` edge has the strength `proven`.
- Add the node kinds `Table`, `View`, and `Package`, and the edge kinds `REFERENCES` and `DEPENDS_ON`. A SQL `CREATE TABLE` statement gives a `Table` node, and a `CREATE VIEW` statement gives a `View` node. A foreign key gives a `REFERENCES` edge from its table. The edge targets the table node when the same file creates exactly one table of that name, else the table name. A `FROM` or `JOIN` of a view gives a `USAGE` edge from the `View` node. SQL stays opt-in: the schema nodes need the build feature `all-languages` or `lang-sql`.
- Read the package name and the dependencies of `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, and `pom.xml`. A manifest with a package name gives a `Package` node, with the ecosystem as its label. Each dependency gives a `DEPENDS_ON` edge. The edge targets the `Package` node when the tree has exactly one other package of that ecosystem with that key, else the dependency name. A Python key is the PEP 503 (Python Enhancement Proposal 503) normal form. A `pom.xml` replaces `${project.groupId}`, `${groupId}`, and `${project.parent.groupId}` from the same file. A commit that changes a manifest rebuilds the partition of every manifest.
- `impact` accepts `DEPENDS_ON` and `REFERENCES` in `kinds`, and `file_graph` accepts them in `edge_kinds`. The default kinds of `impact` do not include them. With `include_unproven`, `impact` follows them by name. A `DEPENDS_ON` name matches only a package of the same ecosystem with an equal package key. `search_nodes` and `get_node` accept the new node kinds.
- `giraph mcp --http <ip:port>` serves the MCP tools over Streamable HTTP (Hypertext Transfer Protocol) at the path `/mcp`. Every start needs a bearer token from `--token-file` or `GIRAPH_MCP_TOKEN`, of at least 16 bytes. A request without the token gets status 401. A request with an `Origin` header gets status 403. `--allowed-host <name>` adds a `Host` value for a reverse proxy. The server has no TLS (Transport Layer Security); put a reverse proxy in front of it. It holds at most 64 connections and closes a connection that sends no request head in 10 seconds. An HTTP session lists no tool that writes. See `docs/mcp-server.md`, section "HTTP transport".
- `giraph mcp --http` takes `--project <name>=<path>`, repeatable. Each tool then takes the argument `project`, which is required with two or more projects. The server holds the views of at most 8 projects and closes the least recently used one. Each live session can hold up to 3 folds at the peak of a call.
- The MCP server lists the resources `giraph://status` (the `graph_status` result) and `giraph://tools` (one line for each tool), and `giraph://status/<name>` for each project. Standard input and output also answers `resources/list` and `resources/read`.
- Slang files (`.slang`, `.slangh`) get the C++ rules for methods in a class body, namespace scopes, and parameter signatures (OpenSpec changes `slang-first-class` and `slang-member-lookup`). An `interface` gives an `Interface` node. The methods of an `extension S { .. }` block get the qualified name `S.<method>`. `import a.b;` and `__exported import a.b;` are module imports. The new resolver `slang` proves the file of a module import and a call through the imported modules. It proves a call only when exactly one definition is in the candidate set: the members of the enclosing types, their visible extensions and bases, the enclosing namespaces, and the visible modules. The Slang row version goes to 5, and the resolver adds its name and version to the engine fingerprint.
- `callers` and `impact` accept `cross_language` (default `false`) (OpenSpec change `unproven-match-scope`). An answer with unproven matches has `same_name`: the number of other nodes of the view with the name and a kind of the same class in the same language family. The field is absent when the number is 0.

### Changed

- A Markdown heading now nests under the heading above it with a lower level: its qualified name is the heading path, and its span runs to the next named heading of the same or a higher level. The `markdown` row version goes to 3 and the `rst` row version goes to 2.
- The queue protocol of the embed queue moved to the module `queue`, with one instance for the embed queue and one for the document queue. The log line of a skipped queue line is now `giraph <name>: line ... skipped: ...`, and its reason for a bad line is `not a commit id`.
- **Breaking:** The engine fingerprint also hashes the list of node kinds, the map from node labels to node kinds, the list of edge kinds, and the name and version of each engine pass (`pass domain v1`, `pass manifest v1`, `pass notes v2`, `pass packages v1`). The fingerprint changes with this release, so the next delta of an existing graph repository rebuilds every partition. An older binary cannot read a delta with a new kind: it fails with `unknown node kind <kind>` or `unknown edge kind <kind>`. Upgrade every machine of a shared graph repository together.
- **Breaking:** `gg_extract::Def` has the new field `references`, and `gg_extract::FileFacts` has the new field `package`. An out-of-tree plugin that builds a literal of these structs must add the fields.
- Every error text that starts with `usage: ` now gives exit status 2. Before, only the full usage text did.
- `commit_changes` uses a fold cache of its own. A long `commit_changes` or `branch_impact` call no longer makes a call of another tool at a new view wait.
- `giraph mcp` ends the runtime with `shutdown_background`, so a blocking fold does not keep the process alive after standard input closes.
- Every writer of the graph repository after `init` takes the graph lock through one check: it reads `giraph.graphRepo` again under the lock. The writers are a hook worker, a watcher cycle, the watcher stop, `backfill`, and `fetch`. When the key is gone or names another path, the writer writes nothing. It also appends no embed queue line and starts no `git gc --auto`.
- A usage error of any command now exits with status 2. Before, some usage errors exited with status 1, for example `giraph search` with no text.
- A Python call in a parameter default, a decorator, or a class base resolves in the scope around the definition. Before, a nested function of the same name could take the call.
- A Python call directly in a class body looks up the class first: `y = f()` in `class C` calls `C.f`. A lambda body or a comprehension in a class body does not see the class, except in the first iterable of the comprehension. A lambda default sees the class, as a method default does.
- A Python class binding counts only when it starts on a line before the call or the read. Before it, Python reads the module name, so `y = q()` before `def q()` in a class body calls the module `q`.
- A Python class binding takes effect after its whole statement. So a default in a multi-line method header calls the module function of that name. A class binding under an `if`, a loop, a `match`, or a `with` gives no proven target. The class body can fall back to the module there.
- A base of a Python class inside a class body resolves in that class body: `class D(Base)` in `class Outer` inherits `Outer.Base`, and `self.m()` in `D` calls `Outer.Base.m`.
- A walrus in a Python parameter default, a lambda default, a decorator, or a class base binds the enclosing function. So a read of that name gives no `READS` edge to a module variable.
- A Python property getter and its setter are separate scopes, and so are a class and a function of one name. A nested function of one no longer takes a call in the other.
- A Python parameter no longer hides a call in its own default: `def g(helper, a=helper())` calls the module `helper`.
- A `del (A, B)` or `del [A, B]` in Python gives no `READS` edge.
- Python extraction is linear in the depth of an expression again. A sum of 8,000 names takes 12 ms; the first branch build took 916 ms.
- A call inside a lambda inside a Python comprehension, whose name is a target of that comprehension, is a `USAGE` edge: `[lambda: f() for f in fs]` no longer gives a `CALLS` edge to a module-level `f`.
- **Breaking:** The delta format has the new edge kind `READS`. An older binary rebuilds its own index store, because it sees the schema-2 tables. An older binary cannot fold or advance a graph repository that holds a `READS` delta. It fails with `unknown edge kind READS`. The Python row version goes to 6 and the Python resolver version goes to 5, so the engine fingerprint changes. The first delta after the upgrade extracts each Python file again.
- `giraph mcp` starts in a directory with no graph repository, and in a directory that is not a git worktree. Before, it stopped before `initialize`, and an MCP client showed only `Connection closed`. Now each tool call gives a tool error that names the directory and `giraph init`. When the graph repository is found but does not open, the tool error is `graph repository <path> did not open: <cause>; call the tool again`. A deadline or a cancel of the tool call does not stop the open. After `giraph init`, the next tool call opens the graph repository, with no restart of the client. An open after the start gives no `semantic_search`. A bad `--store` or `GIRAPH_INDEX_URL` value still stops the server at the start.
- **Breaking:** A tool call with an argument name that the input schema of the tool does not define is a tool error: `unknown argument <name>; valid arguments: <names>`. Before, the server ignored the argument. The rule applies to every tool. Each input schema has `additionalProperties: false`. A known argument with the value `null` still counts as absent.
- **Breaking:** `search_nodes` with no `field` matches the query against the qualified name and against the name: `mode: "exact"` and `mode: "prefix"` match either field, and `substring` matches the qualified name. Before, the default field was `qn`, so `mode: "exact"` found no bare name.
- **Breaking:** `search_nodes` returns the nodes whose name equals the query first. Then it returns the nodes whose name starts with it, then the other matches. Each part is in the byte order of the qualified name. Before, the order was the qualified name only. With no `kinds` and no `file_prefix`, the result has no node of a data file (JSON, YAML, TOML, Markdown, and the other data rows). `include_data: true` keeps them. A `File` or `Folder` node stays.
- The index store schema goes from version 1 to version 2: each node row holds the name of the language row of its file. The server builds each existing `sqlite` store again at the first request. The store is a cache, so the rebuild loses no data.
- The `sqlite` slot records a digest of the language table of the binary. The digest holds the name and the extensions of each language row. It also holds the row that the path rules give to a fixed list of paths (`.env.*`, Dockerfile variants, compound extensions). When a binary with another language table opens a slot, the server builds the slot again. So an older and a newer binary that share a state directory build the store again at each switch.
- **Breaking:** `get_node` with `qn` uses the candidate rule of the node reference. When no node has the exact `qn`, the nodes whose `qn` ends with `.` and the text match. With no `file` and no `kind`, a node of a data file is no candidate. With `file`, a `Folder` partition `<dir>/` matches, and the name inside the file matches too. A `qn` that names more than 10,000 nodes is the error `too many matches for <text>; add file`. Before, `get_node` returned the first 50 nodes of the exact `qn` only.
- **Breaking:** In the `names`, `edges`, and `outline` shapes of `file_graph`, `deps` is `{count}`, the number of dependency rows. Only the `full` shape lists the rows.
- **Breaking:** The watcher no longer writes its pid to `watch.lock`. It writes the pid to `watch.pid`. For a watcher of an older version, `giraph watch --stop` of this version prints `pid unknown`. The stop itself still works.
- The stop channel is a local named pipe on Windows. On Unix it stays the socket `watch.sock`.
- A variable whose value is a `require` call gives no `Variable` node, also for a destructuring `const { a, b } = require("./m")`. These nodes were import bindings. The change applies to JavaScript, TypeScript, TSX, and ArkTS files, and to the scripts of HTML, Vue, Svelte, and Astro files. A search for such a name now finds only its definition.
- A module specifier can now resolve to a file instead of a directory index. For example, `./one` resolves to `one.js` when `one.js` and `one/index.ts` both exist. Before, it resolved to `one/index.ts`. TypeScript with `allowJs` uses the same order.
- Fewer wrong `CALLS` edges in TypeScript and JavaScript. A call of a parameter of an enclosing function is a `USAGE` edge. A name with an import and a top-level declaration of the same name gives a `USAGE` edge. A parameter passed on as an argument gives no `USAGE` edge.
- A TypeScript or JavaScript call of a module-level name now gives a `CALLS` edge only when a top-level statement declares that name. An object-literal method or a function nested in another function no longer takes the call: `fetch()` stays a `USAGE` edge next to `{ fetch() {} }`. A declaration that has no node of its own, such as `const h = function () {}`, `const h = function f() {}()`, or `declare const fetch`, also gives a `USAGE` edge, and so does a name with a function declaration and an assignment (`var h = ..; function h() {}`). A call of a name that an enclosing function body, block, `catch` clause, or `for` header declares goes to that declaration, or gives a `USAGE` edge when the declaration has no node (`const { x } = useX()`, `useState`, `useCallback`). A call in an object-literal method of the name of an import, as in `{ log(m) { log(m); } }`, now goes to the import.
- **Breaking:** The qualified name of a Go or templ method now holds its receiver type: `util.Widget.Bump`, not `util.Bump`. Two methods of one name on two types of one file are now two nodes, and `callers` of one method no longer answers for the other. The qualified name is part of the node id, so each Go method gets a new id. A stored id of an older graph gives the error "unknown node". The first delta after the upgrade extracts each Go file again. `history` by name shows that commit as a removal and an addition of each Go method, with `engine_changed: true`. That delta also holds `RENAMED_FROM` lineage edges for the unedited methods with a unique text. No tool reads these edges, but they make the delta larger once.
- A parenthesised receiver such as `func (w (*Widget)) M()` now also gives the `DEFINES` edge from the type.
- The overload signatures and the implementation of one TypeScript function now give one node. The node has the signature of the implementation, or of the first signature when the set has no implementation. It spans the whole set and has the `TYPE_REF` edges of every signature. An edit of any signature of the set changes the node, so `commit_changes` and `history` show the edit. A call of an overloaded function through an import is now a `CALLS` edge, not a `USAGE` edge. The change applies to TypeScript, TSX, and ArkTS files, to `.d.ts` files, and to the `<script lang="ts">` blocks of HTML, Vue, Svelte, and Astro files.
- The supervisor link now fails closed on all platforms. A hook worker or watcher child that cannot open its link to the supervisor refuses every write section. It starts no git write.
- **Breaking:** An unproven edge matches a node only when the file of its source and the file of the target are in the same language family. `cross_language: true` turns the rule off. `limit` and `truncated` stay exact. `impact` reads the unproven edges of one depth in one batch, with one edge budget for the call. Before, `callers` and `impact` with `include_unproven` also gave matches from files of other languages.
- The callee of a method call on a name chain is the chain joined by `.`, in Python, TypeScript, TSX, ArkTS, JavaScript, Java, C, C++, CUDA, and Kotlin (OpenSpec change `callee-name-chains`). `p->bump()` gives `p.bump`, and `w?.bump()` gives `w.bump`. The callee of a method call on any other receiver is the method name, and the resolvers prove no target for it. The row versions of these languages, of HTML, Vue, Svelte, and Astro, and of both resolvers go up. The Rust output does not change.
- **Breaking:** Python proves more calls (OpenSpec change `python-proof-coverage`). A top-level `class` binds its name with any base list and body. A decorator on a top-level `def` or `class` no longer withholds the proof of the name. An import at any depth gives an `IMPORTS` edge from the Module node, and an import inside a function proves a call in that function. A name that a function binds in another way, such as an assignment, gets no proof through an outer scope. `self.m()` and `cls.m()` in a class prove the method `m` of that class or of its proven bases when exactly one candidate exists, and so does `this.m()` in TypeScript, TSX, and JavaScript. The Python, TypeScript, TSX, and JavaScript versions and both resolver versions go up.
- Rust: each leaf of a `use` tree records one import with its full path, at any depth of the file, and `extern crate` records one import (OpenSpec change `row-fixes-from-probe`). A call through a top-level `use` alias records the last name of the leaf. C#: the first base of a class or record is an `IMPLEMENTS` edge when the same file defines exactly one type of that name and it is an interface; in every other case it stays an `INHERITS` edge. Kotlin: a member name gives a `USAGE` edge only as a direct call argument, so a member call records one edge. The `rust`, `rustai`, `csharp`, and `kotlin` row versions go up.
- The working overlay of the watcher applies the clean line-ending conversion of git. With `core.autocrlf` or a `text`/`eol` attribute, a dirty file with CRLF line ends now gives the same nodes as the next commit.

## [1.0.1] - 2026-11-14

### Added

- Add one wheel for each release target. `uv tool install giraph --default-index giraph=<URL>` installs the release binary from the PyPI registry of the GitLab project. The wheels hold the same binary as the archives. See the README, section "With uv", and `docs/release.md`.

## [1.0.0] - 2026-11-08

This is the first release under the name giraph. It has the feature set of 0.13.0.

### Added

- Add `docs/cli.md`, the full command-line reference.
- Add a new logo.
- Add a feature overview to the README.
- Add `SHA256SUMS` as an asset of each GitLab release. The GitHub releases of 0.x already had this file.

### Changed

- **Breaking:** Rename the project from gitgraph to giraph. The items below changed their name. Each item is in the source tree of this release.
- Rename the crate, the binary, and the command from `gitgraph` to `giraph`. The release archive is now `giraph-<version>-<target>.tar.gz`. The MCP server reports the name `giraph`.
- Rename the repository configuration file from `.gitgraph.toml` to `.giraph.toml`. The key `graph_repo` stays.
- Rename the git config section from `gitgraph` to `giraph`. The source repository has the keys `graphRepo`, `indexUrl`, `vectorUrl`, `embedModel`, `embedMaxTokens`, `embedMaxMemory`, and `embedPrecision`. The graph repository has the keys `role` and `sourceRoot`.
- Rename the environment variables from the prefix `GITGRAPH_` to the prefix `GIRAPH_`. They are `DEADLINE_SECS`, `MCP_DEADLINE_SECS`, `INDEX_URL`, `INDEX_NAMESPACE`, `VECTOR_URL`, `EMBED_MODEL`, `EMBED_MAX_TOKENS`, `EMBED_MAX_MEMORY`, `EMBED_PRECISION`, and `EMBED_DEADLINE_SECS`.
- Rename the state directory from `<git dir>/gitgraph` to `<git dir>/giraph`. It holds `hook.log`, `watch.log`, the embed queue, the watcher lock, and the stop socket. Each linked worktree has its own directory.
- Rename three items in the graph repository: the lock file `gitgraph.lock` is now `giraph.lock`, the directory `gitgraph/` is now `giraph/`, and the Postgres schema `gitgraph` is now `giraph`. The index store is `giraph/index/`. The SQLite vector store is `giraph/vectors.sqlite`.
- Rename the tracking refs of `giraph fetch` from `refs/gitgraph/remotes/<remote>/src/` to `refs/giraph/remotes/<remote>/src/`.
- Change the author of new graph commits to `giraph <giraph@invalid>`. Existing graph commits keep their author.
- Change the hook line. The four hooks `post-commit`, `post-merge`, `post-rewrite`, and `post-checkout` keep their names. Their line now runs `giraph hook <name>`.
- Rename the grammar repository from `gitgraph-grammars` to `giraph-grammars`. The submodule URL is now `../giraph-grammars`. The submodule path `third_party/grammars` stays.
- Rename the engine in each delta header to `giraph <version>`. The engine fingerprint includes this name, so it differs from every fingerprint of a 0.x release.

- Change the release pipeline. It publishes a GitLab release. It uses no GitHub and no Infisical.
- Move the release scripts from `.github/scripts` to `ci/scripts`.
- Remove the GitHub workflows `ci.yml` and `release.yml`.
- Run the gate on each push to the default branch. A push of a protected tag publishes the release. `docs/release.md` describes the steps.

Names that do not change: the tool names and the arguments of the MCP server, the tag `src/<sha>`, the notes ref `refs/notes/codegraph`, the layout of `deltas/` with `WORKING.jsonl`, the default graph repository path `<repo>-graph`, and the delta format version 1.

### Migration from 0.x

Do these steps in each source repository.

1. Stop the watcher with the old binary: `gitgraph watch --stop`.
2. Install giraph 1.0.0. Remove the `gitgraph` binary.
3. Rename the config section in the source repository: `git config --rename-section gitgraph giraph`.
4. Run the same command in the graph repository.
5. If the source repository has `.gitgraph.toml`, rename it to `.giraph.toml`.
6. In each of the four hook files, delete the line that starts with `GG=` and names `gitgraph`. Delete the file when no other line remains except `#!/bin/sh`. Then run `giraph install`. The command does not recognize the old line and adds a second line. The old line runs the old binary.
7. Delete the old state directory `<git dir>/gitgraph` of the source repository and of each linked worktree.
8. Delete `gitgraph/` and `gitgraph.lock` in the common git directory of the graph repository. The index store builds again when `giraph mcp` starts.
9. Delete the old tracking refs. Run `git for-each-ref --format='%(refname)' refs/gitgraph | xargs -r -n1 git update-ref -d` in the graph repository. The option `-r` stops GNU `xargs` from running the command once on empty input.
10. Run `giraph embed` again if you use a vector store. The default SQLite file moved from `gitgraph/vectors.sqlite` to `giraph/vectors.sqlite` in the common git directory of the graph repository. The Postgres tables moved from the schema `gitgraph` to the schema `giraph`. By default, giraph 1.0.0 reads neither the old file nor the old tables.
11. Rename the `GITGRAPH_*` variables in your shell profile, service files, and CI settings.
12. Change the entry in your MCP client configuration. Use `"giraph": { "command": "giraph", "args": ["mcp"] }`.
13. If you build from source, run `git submodule sync` and update the submodule from `giraph-grammars`.

What the source tree shows:

- The crate sources of 0.13.0 and 1.0.0 differ only in these names and in line wrapping. A text replacement of the names on 0.13.0 gives the 1.0.0 sources.
- giraph 1.0.0 refuses a graph repository that has no `giraph.role` key. Do step 4 first.
- The tag, note, and delta formats and names stay the same.
- The model fingerprint, the vector key, and the table names of the vector store do not contain the project name. A vector URL `sqlite:<absolute path>` can therefore read the old file. The model, the token limit, and the precision must stay the same. The source shows this. No test ran it.
- The engine fingerprint differs from every 0.x fingerprint. `giraph fetch` rejects a remote tag with a different fingerprint.

What a test shows:

- A test made a graph repository with a 0.12.0 binary and three source commits. It ran steps 3, 4, 6, 7, 8, and 9. Then it made a fourth commit. The giraph hook added the graph commit and `giraph backfill --all` found nothing left to do. All four source commits kept their tags.
- The test did not run steps 1, 2, and 10 to 13. It did not run `giraph mcp` on the migrated repository. It did not use a 0.13.0 binary of the old name, because none was available.

## 0.x releases

Versions before 1.0.0 shipped under the name gitgraph; the entries use the new name.

### 0.13.0 - 2026-11-05

#### Changed

- Build the release packages in a self-hosted GitLab pipeline. The pipeline drafts the GitHub release. The GitHub release workflow runs only by hand, as a dry run.
- Push a release tag to GitHub first and to GitLab second. 0.13.0 used this order. Release 1.0.0 replaced it with a GitLab release (see the section 1.0.0).

### 0.12.0 - 2026-11-05

This release has no published package, because the publish job of its GitHub workflow did not start. Use 0.13.0. The OpenSpec change `gitlab-release-pipeline` in `openspec/changes/archive/` records this.

#### Changed

- Use one rule for the name of a definition inside its file. A type named `index` in `index.ts` now shows its method as `index.m` in `commit_changes` and `history`.
- Give the resolver the same rule for `__init__` and `index` files. For languages where a folder is a module, the resolver reads that setting.

### 0.11.0 - 2026-11-04

#### Added

- Add the shape `outline` to `file_graph`. It lists the member names of a file by kind, each with its first line. The benchmark `bench/results/giraph-2026-11-04-outline` measured this in the repository root/gitgraph. For a file with 44 nodes, the answer fell from 1,746 to 310 output tokens, against the `names` shape. The benchmark counts a token as four bytes.

#### Fixed

- Fix the names of definitions in `__init__.py` and `index.*` files.
- Fix the choice of the file module when a TypeScript namespace is in the file.

### 0.10.0 - 2026-11-04

#### Added

- Add the `history` tool. It lists the commits that added, changed, moved, or removed a symbol, and the commits that changed or renamed a file. The arguments are `name`, `path`, `change`, `order`, `rev`, and `limit`.
- Add the shape `edges` to `file_graph`. It gives the edges and the deps without the nodes.
- Add the argument `shape` with the values `full` and `names` to `search_nodes`, `callers`, and `callees`.

#### Changed

- **Breaking:** Shorten the `view` block of every answer except `graph_status` and `commit_changes`. It has the fields `source_head`, `exact`, `working`, and `engine_match`. It adds `graph_source` when `exact` is false. `graph_status` keeps the full block.

### 0.9.0 - 2026-11-04

#### Added

- Add the `commit_changes` tool. It lists the names that one commit added, changed, and removed, grouped by file. A node that only moved lines is a count in `moved`.
- Add the argument `shape` to `impact`. The values are `full`, `names`, and `files`. The shape `files` gives one item for each affected file.

#### Fixed

- Fix `--version`. It no longer fails in a deleted directory and no longer fails on a closed standard output.
- Fix the usage text. It lists `-V`.
- Fix the release publication when a published release and a draft have the same name.

### 0.8.0 - 2026-11-02

#### Added

- Add the edge kind `TYPE_REF`. It links a function, a method, a field, or a type alias to the type names in its signature. Rust, RustAI, TypeScript, TSX, and Python have it.
- Accept `TYPE_REF` in the `kinds` argument of `impact` and in the `edge_kinds` argument of `file_graph`.

#### Changed

- Limit `USAGE` edges by name in `impact`. They join only when `kinds` names `USAGE` or `CALLS`, or when `kinds` is empty.
- Index all files again at the next delta, because the extractor changed.

#### Fixed

- Fix the Rust callee of a method call on a call result. It is now the method name, not source text. A name chain on several lines has no line break.

### 0.7.0 - 2026-11-02

#### Added

- Add `giraph backfill --all`. It tags every commit that `HEAD` reaches and that has no tag, parents first. It covers the commits of merged branches.
- Add `bench/`, a benchmark harness. It compares the cost and the accuracy of git, GitNexus, and giraph on a corpus of questions.

#### Fixed

- Fix the memory use of `giraph embed`. It turns off the ONNX Runtime optimizer `ReshapeFusion` and the memory arena. It limits each model call to 8 texts and 2048 padded tokens.
- Embed up to 1000 texts in one call and store them in one transaction. On a repository with 6,255 nodes, the peak memory fell from 9.7 GB to 3.4 GB, and the time fell from 2,564 s to 808 s.

### 0.6.0 - 2026-11-02

#### Added

- Add the arguments `shape` and `edge_kinds` to `file_graph`. The shape `names` gives the members with edge counts. `edge_kinds` filters the edge lists.
- Add `IMPLEMENTS` edges for declared implementations in Java, Apex, PHP, TypeScript, TSX, ArkTS, Kotlin, C#, Swift, Scala, and Ruby.
- Name the last segment of the callee for C++ and CUDA path calls, for PHP namespaced calls, and for Perl package calls.
- Record a USAGE of the last segment when a C++ or CUDA path is a call argument.
- Record the innermost name of a qualified base in C++, CUDA, HLSL, and Slang.

#### Changed

- List declared implementors under `IMPLEMENTS`. `impact` with `kinds: ["INHERITS"]` no longer lists them.
- Drop the type arguments from C# and Scala callees. `Enumerable.Empty<string>()` gives `Enumerable.Empty`.
- Index all files of the changed languages again at the next delta.

#### Fixed

- Fix the base list of a Scala class with `with`, a Swift class with several protocols, and a Kotlin class with `by`. Each base is now one name.
- Fix the Ruby base name. It is cut at the last `::`.

### 0.5.0 - 2026-11-01

#### Added

- Name the last path segment as the callee for Rust calls such as `a::b::f()` and `Type::method::<T>()`. `callers` and `impact` now find these call sites.
- Add `IMPLEMENTS` edges from the type to the trait for `impl Trait for Type` blocks in Rust.
- Follow `INHERITS` and `IMPLEMENTS` edges by name in `impact` when `include_unproven` is true.

#### Changed

- Index all Rust files again at the next delta.

### 0.4.0 - 2026-10-31

Version 0.3.0 has no tag. Its changes are in this section.

#### Added

- Add the language RustAI with the extension `.rai`. It extends the Rust grammar with `spec` and `invariant` blocks.
- Add the setting `--max-memory <size>` for `giraph embed`. It limits the memory of one model call. The default is 8 GiB.
- Add the setting `--max-tokens <n>`. The default is 1536.
- Add the setting `--precision fp32|fp16|int8`. The default is fp16 for the default model and fp32 for other models.
- Sort texts by token count before a model call.

#### Changed

- **Breaking:** Change the model fingerprint with the new defaults. The next embed run embeds the whole graph again.
- Use the vendored Rust grammar for Rust.
- Index all Rust files again at the next delta.

#### Fixed

- Fix the memory peak of `giraph embed` on a large first run.
- Keep a bad embed setting from stopping `giraph mcp`. The tool `semantic_search` is not listed, and the server logs the error.

### 0.2.0 - 2026-10-30

#### Added

- Add `giraph --version` and `giraph -V`. They print `giraph <version>` and exit with status 0.

### 0.1.0 - 2026-10-30

This is the first release.

#### Added

- Add the graph repository. It is a second git repository with one graph commit for each source commit. The tag `src/<sha>` links the two. The note in `refs/notes/codegraph` mirrors the link.
- Add the nodes `File`, `Folder`, `Module`, `Class`, `Function`, `Method`, and `Variable`.
- Add the edge kinds `DEFINES`, `CONTAINS`, `IMPORTS`, `CALLS`, `USAGE`, `INHERITS`, `IMPLEMENTS`, and `RENAMED_FROM`.
- Add the commands `init`, `install`, `index`, `backfill [--since <rev>]`, `watch [-d | --stop]`, `push`, `fetch`, and `hook`.
- Prove `CALLS` edges for Python and TypeScript through imports and local definitions. Other languages give `USAGE` edges.
- Read more than 150 languages with tree-sitter grammars. `docs/port-status.md` lists them. Eight very large grammars need the build feature `all-languages`.
- Install four git hooks. They never block git, and they stop after 20 seconds.
- Add the watcher. It keeps `deltas/WORKING.jsonl` equal to the delta of the working tree against `HEAD`.
- Support linked worktrees. Each worktree has its own graph worktree.
- Share graphs between machines with `giraph push` and `giraph fetch`. `fetch` adopts only tags that pass the checks.
- Write the same bytes for the same source commit and the same giraph version.
- Add the MCP server `giraph mcp`. It has the tools `graph_status`, `search_nodes`, `get_node`, `callers`, `callees`, `impact`, and `file_graph`. It answers from the checked-out commit and the uncommitted edits.
- Add the index store for the server. The backends are `memory` and `sqlite`. Select one with `--store`.
- Add the embedding store, `giraph embed`, `giraph search`, and the tool `semantic_search`. They need the build feature `embed`. The vector store is SQLite, or Postgres with the feature `vector-postgres`. The default model is `jinaai/jina-embeddings-v2-base-code`.
- Publish packages for Linux x86_64 and macOS Apple silicon. They have the default features only.
- Add the README, `docs/mcp-server.md`, `docs/embedding-store.md`, and `docs/release.md`.

[Unreleased]: https://gitlab.example.com/root/giraph/-/compare/v2.1.0...main
[2.1.0]: https://gitlab.example.com/root/giraph/-/tags/v2.1.0
[2.0.1]: https://gitlab.example.com/root/giraph/-/tags/v2.0.1
[2.0.0]: https://gitlab.example.com/root/giraph/-/tags/v2.0.0
[1.0.1]: https://gitlab.example.com/root/giraph/-/tags/v1.0.1
[1.0.0]: https://gitlab.example.com/root/giraph/-/tags/v1.0.0

The history before 1.0.0 is in the repository root/gitgraph.
