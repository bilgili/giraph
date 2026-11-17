## ADDED Requirements

### Requirement: Exclude file
When the indexed tree has a file `.giraphignore` at its root, the engine SHALL read patterns from it in the gitignore syntax. A `{` or a `}` in a pattern SHALL be a literal character, as in git, which has no `{a,b}` alternation. A path that the patterns exclude SHALL be outside the tree domain. A path SHALL be excluded when the patterns exclude the path or one of its parent folders, so a `!` pattern SHALL NOT re-include a file of an excluded folder, as in git. The match SHALL be case-sensitive on every host. The engine SHALL ignore a leading UTF-8 byte order mark of `.giraphignore`, as git does. The engine SHALL read `.giraphignore` only from the tree that it indexes, and only at the root of that tree. A Folder node SHALL exist only for an ancestor of an indexed file. The engine fingerprint SHALL NOT depend on the content of `.giraphignore`. The exclude rule SHALL be one engine pass of the fingerprint.

#### Scenario: Excluded folder
- **WHEN** `.giraphignore` holds `vendor/` and the tree has `vendor/lib.py` and `src/app.py`
- **THEN** the delta has nodes for `src/app.py` and no node with a file under `vendor/`
- **AND** the delta has no Folder node `vendor`

#### Scenario: Re-included file
- **WHEN** `.giraphignore` holds `gen/*` and `!gen/api.py`
- **THEN** the delta has nodes for `gen/api.py` and no node for other files under `gen/`

#### Scenario: File of an excluded folder
- **WHEN** `.giraphignore` holds `gen/` and `!gen/api.py`
- **THEN** the delta has no node with a file under `gen/`

#### Scenario: Byte order mark
- **WHEN** `.giraphignore` starts with a UTF-8 byte order mark followed by `vendor/`
- **THEN** the delta has no node with a file under `vendor/`

#### Scenario: Braces are literal characters
- **WHEN** `.giraphignore` holds `*.{js,ts}` and the tree has `a.js` and `x.{js,ts}`
- **THEN** the engine excludes `x.{js,ts}` and does not exclude `a.js`

#### Scenario: Exclude file below the root
- **WHEN** `src/.giraphignore` holds `*.py` and the tree has `src/app.py`
- **THEN** the delta has nodes for `src/app.py`

### Requirement: Domain change by commit
When a commit changes `.giraphignore`, the delta of that commit SHALL remove the nodes of each newly excluded path and SHALL add the nodes of each newly included path. The delta SHALL also re-resolve each file whose resolution probed such a path. The fold at that commit SHALL equal a full index of that commit.

#### Scenario: Commit that only edits the exclude file
- **WHEN** a commit adds the line `tests/` to `.giraphignore` and changes no other file
- **THEN** the delta removes every node with a file under `tests/`
- **AND** the fold at that commit equals `giraph index` of that commit

#### Scenario: Excluded import target
- **WHEN** `app.py` imports `lib.util`, and a commit adds `lib/` to `.giraphignore`
- **THEN** the `IMPORTS` edge of `app.py` in the fold at that commit has `to_name` `lib.util`
- **AND** the fold at that commit equals `giraph index` of that commit
