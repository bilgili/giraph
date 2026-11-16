## Context

`query::unproven_to(r, name, kinds, limit)` reads the edges whose `to_name` has the last segment `name` (design D13 of `add-mcp-query-server`), through `GraphRead::edges_to_last`. The sqlite store has an index on that segment; the memory store scans. `unproven_to` runs over the working overlay, which is a `GraphRead`, so the same read covers the working edges. The read does not look at the source node of an edge. `GraphRead` has no offset and no cursor.

`impact` calls `unproven_to` one time for each node of the frontier of a depth. `edges_to_last` already takes a list of names.

`gg_extract::registry().for_path` gives the language plugin of a path. A node carries its file path. The `giraph` crate links `gg-extract`.

The change `query-answer-economy` gives each node row of the index store the name of its language row, and gives `edges_to_last` an optional set of languages for each name: the read then returns an edge only when the language of its source node is in the set, before the limit.

## Goals / Non-Goals

**Goals:**
- An unproven answer holds only edges from code that can call the node in its language.
- `limit` and `truncated` are exact with the rule.
- An agent can see that a name has more than one definition.
- No change of the graph format.

**Non-Goals:**
- A match by the receiver or the qualifier of a callee (`a.f` against the module `a`). That is resolution, and a resolver owns it.
- Calls between families through a foreign function interface. `cross_language: true` gives the old answer.
- A ranking of unproven matches.

## Decisions

### D1. `gg-extract` owns the family table

`plugin.rs` gets a table keyed by row name, next to `COMPOUND_EXTENSIONS`. `LanguagePlugin::family(&self) -> &'static str` reads it. A row that is not in the table is its own family. These rows share a family:

| Family | Rows |
|---|---|
| `c` | `c`, `cpp`, `cuda` |
| `ecmascript` | `javascript`, `typescript`, `tsx`, `arkts`, `vue`, `svelte`, `astro`, `html`, `qml` |
| `jvm` | `java`, `kotlin`, `scala`, `groovy` |
| `dotnet` | `csharp`, `fsharp` |
| `shader` | `glsl`, `hlsl`, `slang`, `wgsl` |
| `rust` | `rust`, `rustai` |
| `go` | `go`, `templ` |
| `php` | `php`, `blade` |
| `lua` | `lua`, `luau`, `teal`, `fennel` |
| `beam` | `erlang`, `elixir`, `gleam` |
| `cfml` | `cfml`, `cfscript` |
| `objectscript` | `objectscript_routine`, `objectscript_udl` |
| `verilog` | `verilog`, `systemverilog` |

`objc` is not in the table: the row has no extension of its own (`.m` belongs to `matlab`), so no path has it. `swift` is its own family; `cross_language` covers a call between Swift and C. A path with no plugin has the family `""`, which equals only itself.

A unit test checks that each name of the table is a row of the registry of a build with the feature `all-languages`.

Discarded: a field of `LangSpec`. The row tables hold about 170 full row literals, and each would need the field. Also discarded: a table in the query layer. The registry already maps a path to a row.

### D2. The store applies the rule

`unproven_to` gets the file of the target node and the flag `cross_language`. It computes the rows of the family of that file and passes them to `edges_to_last` as the language set of the name. With the flag, it passes no set. The read cuts at `limit + 1` after the rule, so `truncated` is exact. The overlay implements the same read, so the working edges follow the rule with no second predicate.

Discarded: a filter in the query layer after the read, with a page loop. `GraphRead` has no cursor, so each page is a larger read, and "a kept edge remains unread" cannot be known.

### D3. `cross_language`

`callers` and `impact` get the optional boolean argument `cross_language`, default `false`. It has an effect only with `include_unproven`.

### D4. `impact` reads one batch for each depth

For each depth, `impact` makes one `edges_to_last` call with the names of all frontier nodes, each with the language set of the family of its node. It then gives each returned edge to each frontier node that has the last segment as its name and the language of the source node in its family. Two frontier nodes of one name and different families give two entries of that name with different sets.

One call of `impact` reads at most 8,000 name-targeted edges over all depths. When the budget ends, the walk stops and `truncated` is true. The budget counts every edge that the read returns. It also counts an edge from a node that the walk already reached, and an edge that the dotted-name check drops. At the last level, the cut follows the edge order (kind, then source id). The limit of 1,000 nodes stays.

### D5. `same_name`

This rule applies when `include_unproven` is true and the target is not a File, Folder, or Module node. The server counts the other nodes of the view that have the name of the target. Each such node has a kind of the same class and a language of the family of the target. The kind classes are callable (`Function`, `Method`), type (`Class`), and value (`Variable`). The read is `find_nodes` on the name, with the exact mode, the kinds of the class, and a limit of 1,001. Its `exclude_langs` holds every row outside the family, and `""` unless the family is `""`. So the store keeps the nodes of the family before the limit cuts. The count stops at 100. When the count is not 0, the result carries `same_name: <count>` at the top level. This applies to each shape, the `brief` shape included.

The server makes the read for `callers`, and for the start node of `impact`.

### D6. Tests and documents

- `crates/giraph/tests/unproven_scope.rs`, against the `memory` and the `sqlite` backends:
  - A C++ method and a Java method of one name with one caller each (`w.bump()`): `callers` with `include_unproven` gives one caller for each node, and both with `cross_language`.
  - 60 Java call sites and 5 C++ call sites of one name: `callers` of the C++ node with `limit` 50 gives 5 hits and `truncated` false.
  - A working delta that adds a Java call site: it is not in the answer for the C++ node.
  - Two Python functions of one name give `same_name: 1`; a Module target gives no field.
  - An `impact` walk that passes the edge budget gives `truncated` true and no deadline error.
- `docs/mcp-server.md` and the tool descriptions name the family rule, `cross_language`, and `same_name`.

## No TLA+ model

No TLA+ model: this change adds a filter argument and a count to read-only queries over one read transaction. It has no state machine, no concurrency, and no ordering between steps. The design review confirmed this.

## Risks / Trade-offs

- [A real call between families is hidden by default] → `cross_language: true` shows it. The tool description says so.
- [The family table misses a pair of rows that call each other] → Each row is its own family by default, so the result is a missed unproven hit, not a wrong one. A new pair is one line of the table.
- [A header file `.h` belongs to the `c` family, and C and C++ share it] → They are one family, so the match holds.
- [The edge budget cuts a large `impact` answer] → `truncated` says so. The answer was a deadline error before.
