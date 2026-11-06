## ADDED Requirements

### Requirement: Embed drain supervision
When the binary has the cargo feature `embed`, the watcher daemon SHALL run a drain loop on a thread apart from its cycle loop. The daemon SHALL NOT embed, load a model, resolve a vector URL, or open a vector store in its own process. Every 5 seconds, the drain loop SHALL call `embed::queue::pending` for the state directory. When it is true, the loop SHALL run `giraph embed --queue` as a child under `supervise::run`, with standard input closed, the worktree top as the working directory, the deadline `GIRAPH_EMBED_DEADLINE_SECS` (1800 seconds by default), and the stop flag of the daemon as the cancel flag. The child SHALL call `supervise::worker_init` before any other work. The loop SHALL run at most one drain child at a time. After an exit status other than 0 or a timeout, it SHALL wait before the next run: 1 second first, doubled after each failure, at most 5 minutes, and back to 1 second after a success. Each wait of the loop SHALL check the stop flag at least every 100 milliseconds. On stop, the daemon SHALL end a running drain child through the supervisor and SHALL join the drain thread before it replies to `watch --stop`. The drain child SHALL NOT take the graph repository lock. The cycle loop SHALL keep its deadline and its 2-second update of `WORKING.jsonl` while a drain child runs.

#### Scenario: Watcher drains after commits
- **WHEN** the watcher runs with `giraph.vectorUrl` set and a user makes two commits
- **THEN** within 10 seconds of the second commit a drain child starts, and after it ends both graph commits have coverage rows

#### Scenario: URL set after the watcher started
- **WHEN** the watcher runs, the user then sets `giraph.vectorUrl`, and makes a commit
- **THEN** a drain child embeds the commit with no restart of the watcher

#### Scenario: Store down
- **WHEN** the vector store is unreachable and the queue holds a line
- **THEN** the drain loop runs the child again with waits that grow to 5 minutes, and the queue line stays

#### Scenario: Stop during a drain or a wait
- **WHEN** a user runs `giraph watch --stop` while a drain child runs or while the drain loop waits
- **THEN** the drain child and its children end, the watcher exits, and `watch --stop` exits with status 0 within its 5-second limit

#### Scenario: Daemon killed
- **WHEN** the watcher daemon gets SIGKILL while a drain child runs
- **THEN** the drain child group ends and `embed.lock` becomes free

#### Scenario: Long drain
- **WHEN** a drain child embeds a large fold for longer than 2 seconds and the user saves a file
- **THEN** `deltas/WORKING.jsonl` holds the new delta within 2 seconds
