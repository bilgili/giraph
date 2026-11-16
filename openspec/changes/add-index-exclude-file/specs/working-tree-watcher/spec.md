## ADDED Requirements

### Requirement: Working exclude file
The watcher SHALL read `.giraphignore` from the working tree. An uncommitted edit of `.giraphignore` SHALL change `deltas/WORKING.jsonl` by the domain rule of the engine.

#### Scenario: Uncommitted exclude
- **WHEN** the watcher runs and a user adds `scripts/` to `.giraphignore` without a commit
- **THEN** `WORKING.jsonl` removes the nodes of the files under `scripts/`
