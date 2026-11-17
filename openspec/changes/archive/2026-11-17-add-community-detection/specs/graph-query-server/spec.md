## ADDED Requirements

### Requirement: Community tools
The server SHALL list the tools `communities`, `get_community`, and `bridges`. `communities` SHALL take `limit`, and SHALL return each community with `id`, `label`, `size`, and `cohesion`, sorted by size, largest first, then by `id`, plus `total`, the count of communities. `get_community` SHALL take `id` and `limit`, and SHALL return the community with its members as `{id, name, kind, file}` and its internal edges as `{kind, from, to}`, each list under `limit`. An `id` that names no community SHALL give the tool error `unknown community <id>`. `bridges` SHALL take `limit`, and SHALL return the bridges by the bridge rule, each with its edge, both end nodes as `{id, name, file}`, both community ids, `pair_edges`, and `score`. Each result SHALL obey the result limits. Each result SHALL carry a `view` block with `working` set to `ignored`, because communities come from the committed graph only.

#### Scenario: List communities
- **WHEN** a fixture has two groups of functions that call only inside their group, and a client calls `communities`
- **THEN** the result holds two communities, each with cohesion above 0

#### Scenario: Bridge edge
- **WHEN** one function of the first group calls one function of the second group, and a client calls `bridges`
- **THEN** the result holds that edge with the ids of both communities

#### Scenario: Unknown community
- **WHEN** a client calls `get_community` with an id that is not the id of a community
- **THEN** the result has `isError` true and names the id

## MODIFIED Requirements

### Requirement: Working overlay
The server SHALL apply `deltas/WORKING.jsonl` of the graph worktree of its source worktree on top of the fold only when all of these hold: `view.exact` is true; the file header has kind `working`, `base_source_sha` equal to `h`, and `parent_graph_rev` equal to the graph commit of the view; a connection to the stop channel of the watcher succeeds and its peer runs as the same user; and the records pass the shared delta validator against the fold. On Unix, the server SHALL make the connection to `watch.sock` relative to a descriptor of the state directory and not through the absolute socket path. On Windows, the server SHALL open the named pipe of the stop channel, and SHALL treat a busy pipe that gets no free instance within 100 milliseconds as no watcher. Otherwise it SHALL answer from the fold alone. A tool that answers from the committed graph only SHALL NOT read the file, and SHALL set `view.working` to `ignored`. Otherwise `view.working` SHALL be `applied`, `absent`, `no_watcher`, `probe_error`, `stale_base`, or `invalid`. The server SHALL read the file on each call of another tool and SHALL decode it again only when the blake3 hash of its bytes changes. The server SHALL NOT use the device, inode, size, or modification time of the file as a cache key. The server SHALL NOT write the working delta to its index store.

#### Scenario: Live edit
- **WHEN** the watcher runs and a user adds a function `g` to a tracked Python file and saves it
- **THEN** after `WORKING.jsonl` holds the change, `search_nodes` with query `g` returns the node and `view.working` is `applied`

#### Scenario: Killed watcher
- **WHEN** the watcher was killed with `SIGKILL` (or `TerminateProcess` on Windows) after it wrote `WORKING.jsonl`
- **THEN** results do not contain the working changes and `view.working` is `no_watcher`

#### Scenario: Base of another commit
- **WHEN** `WORKING.jsonl` names a `base_source_sha` other than the source `HEAD`
- **THEN** results do not contain the working changes and `view.working` is `stale_base`

#### Scenario: Long state directory path
- **WHEN** the absolute path of `watch.sock` is longer than 104 bytes and a live watcher runs
- **THEN** the server applies the working delta

#### Scenario: Probe does not block a watcher start
- **WHEN** the server checks the watcher many times while a user runs `giraph watch -d`
- **THEN** `giraph watch -d` starts the watcher

#### Scenario: Committed-only tool
- **WHEN** the watcher applies a working delta that adds a call, and a client calls `communities`
- **THEN** the result does not contain the working change and `view.working` is `ignored`
