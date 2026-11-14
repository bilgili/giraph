## MODIFIED Requirements

### Requirement: Working overlay
The server SHALL apply `deltas/WORKING.jsonl` of the graph worktree of its source worktree on top of the fold only when all of these hold: `view.exact` is true; the file header has kind `working`, `base_source_sha` equal to `h`, and `parent_graph_rev` equal to the graph commit of the view; a connection to the stop channel of the watcher succeeds and its peer runs as the same user; and the records pass the shared delta validator against the fold. On Unix, the server SHALL make the connection to `watch.sock` relative to a descriptor of the state directory and not through the absolute socket path. On Windows, the server SHALL open the named pipe of the stop channel, and SHALL treat a busy pipe that gets no free instance within 100 milliseconds as no watcher. Otherwise it SHALL answer from the fold alone. `view.working` SHALL be `applied`, `absent`, `no_watcher`, `probe_error`, `stale_base`, or `invalid`. The server SHALL read the file on each tool call and SHALL decode it again only when the blake3 hash of its bytes changes. The server SHALL NOT use the device, inode, size, or modification time of the file as a cache key. The server SHALL NOT write the working delta to its index store.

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
