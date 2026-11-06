## ADDED Requirements

### Requirement: Definition scope
The engine SHALL expose one function that gives the definition scope of a file. The definition scope SHALL be the qualified-name prefix of the top-level definitions of the file. The input SHALL be the path and the module qualified name of the file. For a language whose module is its folder (`module_is_dir`), the definition scope SHALL be the module qualified name. For another language, let S be the last segment of the path without its extension, by the rule of the module qualified name. A package segment SHALL be `__init__` or `index`. When S is a package segment and the module qualified name ends with `.` and S, the definition scope SHALL be the module qualified name without that end. When S is a package segment and the module qualified name is S, the definition scope SHALL be empty. In all other cases the definition scope SHALL be the module qualified name. The qualified-name builder of the extractor and the resolver SHALL use this rule. A plugin SHALL tell the engine whether its module is its folder. A plugin that does not tell SHALL count as a plugin whose module is not its folder.

#### Scenario: Python package module
- **WHEN** the path is `pkg/__init__.py` and the module qualified name is `pkg.__init__`
- **THEN** the definition scope is `pkg`

#### Scenario: TypeScript barrel module
- **WHEN** the path is `src/index.ts` and the module qualified name is `t.src.index`
- **THEN** the definition scope is `t.src`

#### Scenario: Go folder named index
- **WHEN** the path is `pkg/index/index.go` and the module qualified name is `pkg.index`
- **THEN** the definition scope is `pkg.index`

#### Scenario: Declaration file
- **WHEN** the path is `src/index.d.ts` and the module qualified name is `t.src.index.d`
- **THEN** the definition scope is `t.src.index.d`

#### Scenario: Builder and scope agree
- **WHEN** the extractor builds the qualified name of a top-level definition `n` of any file
- **THEN** the qualified name is the definition scope of the file, a `.`, and `n`, or `n` when the definition scope is empty

## MODIFIED Requirements

### Requirement: Rename lineage
When git reports a rename and a removed and an added definition have equal qualified-name suffix, kind, and signature, or when a removed and an added definition have equal body hashes that are unique in the delta, the delta SHALL contain the remove record, the add record, and one `RENAMED_FROM` edge from the new node to the old node for each moved node. `RENAMED_FROM` edges SHALL be lineage records. The fold SHALL keep them apart from the node and edge sets. The qualified-name suffix SHALL be the name inside the file: the qualified name without the definition scope of the file and its `.`. File nodes and file modules SHALL have the empty suffix. The engine SHALL skip a pairing when a key matches more than one candidate. The engine SHALL detect renames with pinned settings that do not depend on user git config.

#### Scenario: File rename with the same body (AC-10)
- **WHEN** a commit renames `a.py` to `b.py` with no content change
- **THEN** the next delta has, for the File node, one `remove_node`, one `add_node`, and one `RENAMED_FROM` edge
- **AND** each definition in the file has its own triple

#### Scenario: Rename from a barrel file
- **WHEN** a commit renames `src/index.ts` to `src/app.ts`, and the file holds the class `index` with the method `m`
- **THEN** the delta has one `RENAMED_FROM` edge from the new node of `m` to the old node of `m`
