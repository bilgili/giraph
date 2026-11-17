## ADDED Requirements

### Requirement: Working exclude file
The watcher SHALL read `.giraphignore` from the working tree when `git status` lists it, and from the `HEAD` tree otherwise. An uncommitted edit of `.giraphignore` SHALL change `deltas/WORKING.jsonl` by the domain rule of the engine.

#### Scenario: Uncommitted exclude
- **WHEN** the watcher runs and a user adds `scripts/` to `.giraphignore` without a commit
- **THEN** `WORKING.jsonl` removes the nodes of the files under `scripts/`

#### Scenario: Reverted exclude
- **WHEN** the user then removes the line `scripts/` again and no other file differs from `HEAD`
- **THEN** the next watcher cycle deletes `WORKING.jsonl`
