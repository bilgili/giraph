## ADDED Requirements

### Requirement: Exclude file
When the indexed tree has a file `.giraphignore` at its root, the engine SHALL read patterns from it in the gitignore syntax. A path that the patterns exclude SHALL be outside the tree domain. The engine SHALL read `.giraphignore` only from the tree that it indexes. A Folder node SHALL exist only for an ancestor of an indexed file. The engine fingerprint SHALL NOT depend on `.giraphignore`.

#### Scenario: Excluded folder
- **WHEN** `.giraphignore` holds `vendor/` and the tree has `vendor/lib.py` and `src/app.py`
- **THEN** the delta has nodes for `src/app.py` and no node with a file under `vendor/`

#### Scenario: Re-included file
- **WHEN** `.giraphignore` holds `gen/` and `!gen/api.py`
- **THEN** the delta has nodes for `gen/api.py` and no node for other files under `gen/`

### Requirement: Domain change by commit
When a commit changes `.giraphignore`, the delta of that commit SHALL remove the nodes of each newly excluded path and SHALL add the nodes of each newly included path. The fold at that commit SHALL equal a full index of that commit.

#### Scenario: Commit that only edits the exclude file
- **WHEN** a commit adds the line `tests/` to `.giraphignore` and changes no other file
- **THEN** the delta removes every node with a file under `tests/`
- **AND** the fold at that commit equals `giraph index` of that commit
