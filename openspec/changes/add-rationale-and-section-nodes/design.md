## Context

The extractor drops every comment, so the graph holds no rationale. The `markdown` row already emits one def per heading with the label `Section` (`crates/gg-extract/src/lang/markdown.rs`). `kind_for_label` maps no kind to that label, so the builder drops the def. The def has a module-level QN (qualified name) without the parent headings, and its span is the heading line only. The `rst` (reStructuredText) row has no hook and emits no section def.

Facts that constrain the design (source of this snapshot: `crates/gg-extract/src/{lib,defs,facts}.rs`, `lang/markdown.rs`, `lang/rst.rs`, `crates/giraph/src/graph/build.rs`, `crates/giraph/src/serve/{mod,tools}.rs`, `crates/giraph/src/repo/{read,tree}.rs`, `crates/giraph/src/view.rs`):

- Two defs with one key `(kind, file, qn, sig)` in one file merge into one node with the span hull (code-graph-engine "Node key uniqueness"). Two notes or two headings with one QN need a key part that keeps them apart.
- The vendored Markdown grammar nests `section` nodes. The `tree-sitter-rst` 0.2.0 grammar does not: each `section` holds a `title` and its adornment tokens, flat under `document`.
- Comment nodes have grammar-specific names: `comment`, `line_comment`, `block_comment`, and others. A Rust `line_comment` holds `doc_comment` children.
- `extract_with` runs the definitions walk, the imports, the unified walk, the source views, and the `post_extract` hook. Then it computes `parse_incomplete` from the defs.
- The MCP (Model Context Protocol) server is read-only on the graph repository. A tool runs on an overlay of the index store and the working delta. Only `Server::call_once` holds the repository and the view (`Base`). `Base::graph_source` is the source commit of the graph commit of the view.

This change depends on `add-schema-and-package-nodes` (order 4). That change adds `Table`, `View`, `Package`, the `kinds` and `edges` fingerprint lines, and the engine pass lists (its D8).

## Goals / Non-Goals

**Goals:**
- An agent can find the rationale comments of a definition, the definition of a rationale comment, and the heading outline of a document.
- An agent can read the source text of any node without a file read of its own.
- One owner per rule: the row owns the heading syntax, `sections.rs` owns the outline rule, `notes.rs` owns the marker rule and the target rule, `graph::build` owns keys and edges, `serve` owns the blob read.
- Fold equals full index, byte-deterministic deltas, and a fingerprint change.

**Non-Goals:**
- An LLM (large language model) summary of a comment.
- Python docstrings and other string literals. Only comment nodes of the grammar count.
- Comments inside an embedded block (a `<script>` of Vue, Svelte, Astro, or HTML) and in the second C preprocessor views.
- `TODO:` and `FIXME:` markers (D4).
- A node-reference form other than `id` for `get_text`.

## Decisions

### D1. Two node kinds and one edge kind

`gg_extract::Kind` gets `Section` and `Note`, appended after `Package`. `Kind::ALL` grows to twelve entries. `kind_for_label` maps `Section` to `Kind::Section` through `Kind::parse`. No row emits a `Note` label: the builder makes Note nodes from a separate fact list (D5), so no resolver can see a note as a definition.

`EdgeKind` gets `Annotates` (`ANNOTATES`) as its first variant: `ANNOTATES` < `CALLS` in byte order. The existing order test covers it.

The record grammar, the header version, and the store schemas do not change, as in D2 of `add-schema-and-package-nodes`. An old binary fails closed with `unknown node kind Section`.

`NodeKey::new` does not change. A Section and a Note keep their signature (D2, D3).

### D2. Sections: one outline rule for two rows

A new module `crates/gg-extract/src/sections.rs` owns the outline. Its input is the headings of a file in document order, each `(level, name, start_line)`, and the last line of the file. Its output is one def per named heading:

- `label` = `Section`; `name` = the heading text, as the row reads it today.
- `qn` = `ctx.fqn(Some(path))`, where `path` is the `qn_safe_segment` of each named ancestor heading and of the heading itself, joined by `.`. So `## Install` then `### With uv` give the names inside the file `Install` and `Install.With-uv`.
- span = `[start_line, end]`. `end` is the line before the next named heading with a level less than or equal to this level, else the last line of the file.
- `parent` = the QN of the nearest named heading above with a lower level, else `None`.
- `signature` = `""` for the first heading with a given QN in document order, `#2` for the second, `#3` for the third, and so on. So two `## Usage` headings under one parent give two nodes.
- `body_hash` = the hash of the bytes of the span lines.
- `exported` = true.

A heading with an empty name gives no def. Its sub-headings take the nearest named heading above as their parent.

The rows give the levels:

- `markdown`: the `class_def` hook returns `Flow::Handled` without a def. A new `defs_done` hook walks the tree once and collects each `atx_heading` (level = the digit of its `atx_h<n>_marker` child) and each `setext_heading` (level 1 for `setext_h1_underline`, 2 for `setext_h2_underline`). It then calls `sections::outline`.
- `rst`: a new `defs_done` hook collects each `section` node. Its name is the text of the `title` child. Its style is `(has overline, adornment character)`. The level of a style is the order of its first appearance in the file, the docutils rule. The hook then calls `sections::outline`.

The level rule does not use the `section` nesting of the Markdown grammar, so both rows use one rule. Versions: `markdown` 2 → 3, `rst` 1 → 2.

The builder adds one case to its containment loop. A Section with `parent: Some(pq)` gets a `CONTAINS` edge from the Section node of the partition with the QN `pq` whose span holds the start line of the child. Each other Section gets `DEFINES` from the Module node. The parent lookup uses the span, not the signature, so two parents with one QN stay apart.

Discarded: the span of the Markdown `section` node. RST has no such node, and two rules for one requirement would drift.

Discarded: `DEFINES` from the parent section. `DEFINES` means a code definition. A sub-section is document structure, as a file in a folder is, so it is `CONTAINS` (as the proposal says).

### D3. Notes: the marker rule

A new module `crates/gg-extract/src/notes.rs` owns the scan, with `pub const VERSION: u32 = 2` (the pre-merge review changed the lead rule). `extract_with` calls `notes::scan(&mut ctx)` last, after `parse_incomplete`. So the scan sees the final defs and cannot change the coverage signal. A `LanguagePlugin` that does not use `extract_with` gets no notes.

The scan:

1. Prefilter: when the source holds none of the byte strings `NOTE:`, `WHY:`, `SAFETY:`, `HACK:`, and `ADR-`, the scan stops. Most files hold none, so the scan costs one byte search for them.
2. Walk the tree in document order. A node is a comment node when `node.is_extra()` is true and its kind contains `comment`. Comments are extras in the linked grammars, so the rule stays grammar-neutral. A statement kind with the substring, such as a SQL `COMMENT ON ... IS` statement, is not an extra, so a string inside it gives no note. The walk does not descend into a comment node, so a Rust `line_comment` and its `doc_comment` child give one comment.
3. Group the comment nodes. A comment group is a maximal run of comment siblings in which each comment starts its line, and each comment starts on the line after the end line of the previous one (`end_line + 1 == start_line`). A comment that does not start its line is a group of its own. Steps 4 to 7, the span, and the hash use the group, not the single node. Tree-sitter gives one node per `//` or `#` line in Rust, Go, C, JavaScript, TypeScript, and Python. Without the group, a three-line `// SAFETY:` reason gives a note that covers only the marker line.
4. For each line of the comment text, remove the leading spaces and tabs, then the leading characters of the set `/ * ! # ; - % " ' < ( {`, then the spaces and tabs again. These are the comment openers of the linked grammars.
5. A line that starts with `NOTE:`, `WHY:`, `SAFETY:`, or `HACK:` is a hit with the name `NOTE`, `WHY`, `SAFETY`, or `HACK`. The match is case-sensitive.
6. Each `ADR-` followed by one or more ASCII digits, anywhere in the comment text, is a hit when the character before it is not an ASCII letter or digit and the character after the digits is not an ASCII letter or digit. The name is the matched text, for example `ADR-0007`.
7. One comment group gives at most one note per name. The span of each note of a group is the span of the group: the start line of its first comment to the end line of its last comment. The body hash is the hash of the bytes of those lines. An edit of any line of the group changes the note.

### D4. `TODO:` is not a rationale marker

The open question of the proposal is decided: drop `TODO:`. A `TODO` names future work, not the reason for the current code. It is the most common marker, so it would outnumber the rationale notes, and `search_nodes` and `impact` would return mostly tasks. A later change can add it as a separate marker if agents ask for task lists.

### D5. The note fact, its key, and the `ANNOTATES` target

`FileFacts` gets `notes: Vec<Note>`:

```rust
pub struct Note {
    pub name: String,         // NOTE, WHY, SAFETY, HACK, or ADR-<digits>
    pub qn: String,           // <owner qn>.<name>
    pub sig: String,          // "" for the first note of the qn, then "#2", "#3", ...
    pub start_line: u32,      // the comment group span, 1-based, inclusive
    pub end_line: u32,
    pub body_hash: [u8; 16],  // hash of the comment group lines
    pub target: Option<usize>, // index into FileFacts::defs
}
```

The owner QN is the QN of the target def, else the module QN. The signature rule is the ordinal rule of D2 over notes with one QN, in source order.

The candidate defs are the defs whose label has a kind other than `Module`: Class, Function, Method, Variable, Table, View, and Section. The target rule, in this order:

1. Lead rule. The comment group starts its line: only spaces and tabs come before it on its line. No comment of the group is a Rust inner doc comment (`//!`, `/*!`, marked by an `inner_doc_comment_marker` child): an inner doc comment documents its enclosing item. The next named sibling of the last comment of the group starts on the line after the end line of the group: a blank line breaks the lead, so a file or module header note annotates no definition. Let `S` be the next named sibling of the last comment of the group, after the walk skips comment nodes and the kinds `attribute_item`, `inner_attribute_item`, `attribute_list`, `decorator`, `annotation`, and `marker_annotation`. Let `B` be the start line of the first named child of `S` that is not a comment, an attribute, a decorator, or an annotation of the list above; `B` is the start line of `S` when `S` has no such child. A candidate is a lead candidate when its start line is within the lines of `S` and at or before `B`. So the def must begin `S`. The target is the lead candidate with the smallest start line. A tie goes to the longer span, then to the lower def index. Without a lead candidate, the holder rule applies.
2. Holder rule. The target is the innermost candidate whose span holds the start line of the comment: the smallest `end - start`, then the larger start line, then the lower def index.
3. Else the note has no target.

The lead rule comes first. So a comment above a method inside a class annotates the method, not the class, and `# WHY:` above `def fetch` annotates `fetch`. A `// SAFETY:` comment on its own line inside a function body has a statement as `S`, which holds no def, so the holder rule gives the function. A trailing comment (`x = 1  # NOTE: ...`) does not start its line, so the holder rule applies. A note above `impl Foo { fn a() {} }`, `mod m { ... }`, or an `if` block that holds a function has no lead candidate: the nested def starts after `B`. The holder rule then gives the enclosing def, or no target at module level.

The builder (`file_partition`) adds, for each note:

- the node with key `(Note, path, qn, sig)`, `name`, label `Note`, span `[start_line, end_line]`, `body_hash`, `exported` false;
- one `DEFINES` edge from the Module node;
- one `ANNOTATES` edge to the key of `defs[target]` (`kind_for_label` of its label, its QN, its signature), when `target` is `Some`.

The node stores no comment text (proposal). `get_text` reads the text (D6).

The target is always a node of the same partition, so the edge is partition-local and proven. The fold equals a full index with no new affected rule.

Discarded: the target rule in the builder over line numbers. The builder has no tree, so it cannot tell a comment above a method from a comment in the class body.

Discarded: the start line in the note key. Each edit above the comment then changes the id. The ordinal changes only when a note with the same QN appears or disappears above it.

Discarded: notes as `Def` entries with a `Note` label. A resolver looks up defs by name, so a call `SAFETY()` could resolve to a note.

### D6. The tool `get_text`

`get_text` takes `id` (required) and `max_chars` (an integer from 1 to 64,000, default 8,000). It returns `{id, file, span, text, truncated, view}`. It works for every node kind with a span.

Ownership:

- `gg_extract::span_lines(src: &[u8], span: [u32; 2]) -> Option<&[u8]>` owns the span-to-lines rule. It splits at `\n`, keeps the line endings, and gives `None` for a span past the end of the file. The Section and Note body hashes of `gg-extract` use it. In `giraph`, `embed::model::embed_text` calls it and keeps its clamp, template, and version, and `text_of` calls it and keeps its error. `giraph` depends on `gg-extract`, so the lower crate owns the rule.
- `text_of(bytes: &[u8], span: [u32; 2], max_chars: usize) -> Option<(String, bool)>` in `serve/tools.rs` owns the character cut.
- `watch::overlay::Overlay` owns the read of a working file: the regular-file check (`on_disk`), the `read_blob` cap, and the CRLF clean rule. The watcher indexes exactly those bytes.
- `repo::tree::GitTree` owns the read of a committed file: its `ls-tree` map admits regular blobs only, and only an object id goes to `cat-file`.
- `Server::call_once` owns the dispatch. The blob read needs the repository and the view, which only `Server` holds. So `call_once` dispatches `get_text` after it builds the overlay, as it does for `semantic_search`. `tools::call` keeps its signature.

The data flow:

1. `call_once` builds the working id set from the `add_nodes` of the working records only after `Overlay::new` accepts them. On a rejection the set stays empty, as `applied` does. So a rejected `WORKING.jsonl` never sends a read to the disk.
2. It reads the node `n` through the overlay (`query::node`). An unknown id is the error of `get_node`. It also reads the File node of `n.file` through the same overlay.
3. A Folder node or a span that starts at 0 gives the error `node <id> has no text span`.
4. The file path must be relative, with no empty, `.`, or `..` component, no `\`, and no ASCII control character (bytes 0x00 to 0x1F and 0x7F). Else the error is `node <id> has an unsafe path`. The graph repository can come from a remote, so its paths are untrusted input.
5. On the blocking pool, the server gets the `GitTree` of `graph_source`. `Server` caches one `GitTree` per `graph_source` in a `Mutex` slot, so a call runs no `ls-tree` when the view did not move.
6. When the working id set holds the id of the File node of `n.file`, the server builds `watch::overlay::Overlay::new(top, tree, {n.file})`, where `top` is `watch::worktree_top` of the repository, the owner that the watcher uses. The server can start in a subdirectory, so `top` is not `repo.source`. The server reads `n.file` through `TreeView::blob`. Otherwise it calls `tree.blob(&n.file)`, the path that `embed/run.rs` uses. No path goes to `cat-file`, so no new `repo::read` function is necessary.
7. A `Blob::Large` gives the error `file of node <id> is over 1 MiB`. An absent blob gives `file of node <id> is not in the source tree`.
8. The server compares `hash16(bytes)` with the `body_hash` of the File node of step 2. On a mismatch, the error is `file of node <id> changed since the last watcher cycle; retry`, and no byte leaves the server.
9. `text_of` takes `span_lines(bytes, n.span)`, decodes the lines as lossy UTF-8, and counts Unicode scalar values. It keeps whole lines while the total is at most `max_chars`. When the first line alone is longer, it keeps the first `max_chars` characters of that line. `truncated` is true when it cut. A span past the end of the file gives the error `span of node <id> is outside its file`.

`graph_source`, not `source_head`, is the right commit. A fallback view holds the spans of the graph commit, and those spans match the blob of its source commit. A node that the working delta does not add has the same span and body hash as at `graph_source`.

The hash check of step 8 closes three races. The design review TLC (TLA+ model checker) run found each of them:

- After an edit, the disk moves ahead of the span for the debounce (200 ms to 1 s) plus the watcher cycle. An agent that edits a file and then calls `get_text` hits this window.
- A rejected working delta sent the read to the disk with a span of `HEAD`. Step 1 closes it.
- The watcher indexes the bytes after its CRLF clean rule, so a raw disk read differs. Step 6 reads through the same rule.

The check also hides a file that a user swaps in place, or reaches through a symlinked parent folder. Bytes that do not match the indexed hash never leave the server.

The tool reads the source repository and the worktree only. It writes nothing, so the server stays read-only on the graph repository.

The text of 64,000 characters is at most about 384 KB of JSON, below `MAX_RESULT` (1 MiB).

Discarded: `get_section`, a tool for sections only. One tool for every kind answers "show me this function" too.

Discarded: the text in the node. It doubles the delta size of every commented file, and the blob already holds it.

### D7. Fingerprint

- `gg_extract::PASSES` gets `("notes", notes::VERSION)`. The `kinds` line and the `edges` line of `add-schema-and-package-nodes` D8 change by themselves.
- `markdown` 2 → 3 and `rst` 1 → 2 (D2).

The scan reaches every row, so an engine pass line is the one input that fingerprints it. A version bump of every row would be 150 edits that a new row can forget.

### D8. Queries and tools

- `search_nodes` and `get_node` accept `Section` and `Note` through the `Kind::ALL` enum. `impact` and `file_graph` accept `ANNOTATES` through the `EdgeKind::ALL` enum. `IMPACT_KINDS` does not change.
- The rationale of a function: `impact` of the function with `kinds: ["ANNOTATES"]` and `depth: 1`. The `ANNOTATES` edges have node targets, so the call needs no `include_unproven`.
- The definition of a note: `file_graph` of its file with `edge_kinds: ["ANNOTATES"]`.
- `name_class`: `Section` → `[Section]`, `Note` → `[]`. `same_name` of a note would count every `SAFETY` note, which says nothing.
- `Strength::of(Annotates)` is `None`.
- The `impact` and `get_text` descriptions in `serve/tools.rs` and `docs/mcp-server.md` name the recipes.

### D9. Migration

As in `add-schema-and-package-nodes` D9: the fingerprint changes, the next delta rebuilds every partition, and `graph_status` reports `engine_match: false` until then. Old graph commits keep their deltas. An older binary fails closed on the new kinds.

### D10. Determinism

- The headings, levels, styles, markers, and targets come from the tree and the source bytes only.
- The ordinals follow document order. The tie-breaks of D5 end at the def index, which is a function of the source.
- The prefilter is an exact byte search.

## Seams

| Seam | Producer → consumer | What crosses | Owner of the rule |
|---|---|---|---|
| headings | `markdown`, `rst` rows → `sections::outline` | `(level, name, start_line)` | each row for its syntax |
| Section defs | `sections.rs` → `file_partition` | label, QN path, span, parent, ordinal | `sections.rs` |
| `FileFacts::notes` | `notes.rs` → `file_partition` | name, QN, ordinal, span, hash, target index | `notes.rs` |
| `get_text` | `Server::call_once` → `GitTree::blob`, `watch::overlay::Overlay` | source commit, path, span, File node hash | `serve` (dispatch, path check, hash check) |
| span lines | `gg_extract::span_lines` → Section and Note hashes, `text_of`, `embed_text` | blob bytes, span | `gg-extract` (`defs.rs`) |
| fingerprint | `gg_extract::PASSES` → header | `pass notes v2` | `gg-extract` |

## Error cases

- A comment node with invalid UTF-8: the scan reads the bytes as lossy UTF-8. The markers are ASCII, so the result is a function of the bytes.
- A heading text with a `.`: the QN path holds the `.` as written. The QN is for display and lookup; no rule splits it.
- `get_text` errors: unknown id, no span, unsafe path, file over 1 MiB, file absent, file changed since the last watcher cycle, span outside the file, `max_chars` outside 1 to 64,000. Each is a tool error with the id.
- A worktree file that the user deletes after the view: the disk read gives `not in the source tree`. The next call sees a new working delta.
- A worktree file that the user edits after the view: the hash check gives `changed since the last watcher cycle; retry`. The agent retries after the next cycle.

## Test plan

- `model.rs`: the order test covers `ANNOTATES`.
- `gg-extract` tests of `sections.rs`: nested ATX headings, setext headings, an empty heading, two `## Usage` under one parent (`""` and `#2`), the last section to the end of the file; an RST file with overline and underline styles in first-appearance order.
- `gg-extract` tests of `notes.rs`, one fixture per comment family: Rust `//`, `///`, `/* */` with `SAFETY:` in a function body (holder) and `///` above a `#[derive]` struct (lead past the attribute); Python `# WHY:` above `def fetch` (lead) and a trailing `# NOTE:` (holder); TypeScript `// HACK:` above an exported function; a method in a class (lead to the method); SQL `-- NOTE:` above `CREATE TABLE`; `ADR-0007` inside a sentence and `XADR-1` (no hit); a file with no marker (the prefilter path); `TODO:` gives no note; a three-line `// SAFETY:` comment whose note span covers all three lines; a `// NOTE:` above `impl Foo` with a nested method (no lead target); a SQL `COMMENT ON TABLE t IS 'ADR-12'` statement (no note, because the statement is not an extra).
- `tests/index.rs`: the spec scenarios "Nested headings", "Safety comment", and "Comment above a function".
- `incremental_tests.rs`: a commit that adds a `NOTE:` comment to a function, and a commit that inserts a line above two `SAFETY` notes of one function; fold equals full index for both.
- `tests/serve.rs`: `get_text` of a section (the lines to the next heading of the same level), of a function with `max_chars` 100 (`truncated` true, at most 100 characters), of a node of the working delta (the disk text), of a Folder (error), of a node with the path `../x` (error), and of a node with a `\n` in its path (error). Two race cases: an edit after the watcher cycle gives the `changed since the last watcher cycle` error; a rejected `WORKING.jsonl` reads the blob at `graph_source`, not the disk. A CRLF file under `text=auto` gives the cleaned text with no error.
- `serve/tools.rs` unit tests of `text_of`: whole-line cut, first-line cut, CRLF lines, a multi-byte character at the cut.
- `gg-extract/src/defs.rs` unit tests of `span_lines`: a span inside the file, the last line without `\n`, and a span past the end (`None`). The `embed_text` tests stay green.
- `linked_rows.rs` (AC-17): the class-kind set gains `Section`; the pair `("markdown", "Class")` leaves `PENDING`.

## TLA+ model

The design review models the `get_text` read against the watcher in `design.tla` with `design.cfg` (TLA+ is the Temporal Logic of Actions). The invariants are `TypeOK`, `TextMatchesSpan`, and `NoSpuriousError`. Three constants switch the fixes of D6 on:

- `Check` (the hash check of step 8). Without it, `TextMatchesSpan` fails: an edit before the next watcher cycle gives the bytes of one version under the span of another.
- `ClearOnReject` (step 1). Without it, `NoSpuriousError` fails: rejected records still send the read to the disk.
- `CleanRead` (the clean rule of step 6). Without it, `NoSpuriousError` fails on a CRLF file under `text=auto`.

Each new edge stays in the partition of its file, so the fold argument is the per-partition rule of `add-giraph-v1`. The upgrade path is the fingerprint state machine that the archived `signature-type-edges` review modelled.

## Risks / Trade-offs

- [The tree-sitter-python grammar can place a comment that follows a block inside that block] → Such a comment above the next `def` gets the holder rule and annotates the function above. The rule is deterministic, and the note text stays readable through `get_text`.
- [The comment-kind rule (an extra with `comment` in the kind name) can miss a grammar with another name] → The fixtures cover the main families. A row with another name gets no notes, which is safe.
- [`get_text` is a new disclosure of source text] → Before, the server gave names and spans only. `add-http-mcp-transport` makes the tool network-facing. Its threat model and tool list must name `get_text`, the path check, and the File node hash check.
- [New kinds in analysis results] → Community detection, hub and cycle analysis, and the ranked query use fixed kind sets, so notes and sections stay out. `shortest-path` and `impact` with an empty `kinds` list walk `ANNOTATES` and `DEFINES` through Note nodes. `add-orientation-report` and `add-graph-exports` must list `Note` and `Section` as non-code kinds.
- [An inserted note shifts the ordinal of the notes below it with the same QN] → Only notes of one QN shift, and their spans shift anyway.
- [`get_text` reads files of the user] → It reads only regular files below the source worktree, after the path check, with the 1 MiB cap.
- [`FileFacts` gains a public field] → An out-of-tree plugin crate that builds a literal must add it.

## Open questions of the proposal

- Is `TODO:` a rationale? No (D4).

## Composition with the other changes of this group

- `add-schema-and-package-nodes` comes first. It adds `Table`, `View`, and `Package`, the `kinds` and `edges` lines, and `PASSES`. This change appends `Section` and `Note` after `Package` and adds `("notes", notes::VERSION)`. Table and View defs are note targets.
- `add-index-exclude-file` does not touch extraction. An excluded file has no partition, so it has no notes and no sections.
- `add-schema-and-package-nodes` must merge first. It lands the fingerprint mechanism of its D8 (the `kinds`, `labels`, `edges`, and `pass` lines, the `PASSES` lists, and `LABEL_KINDS`) as the first commit of the group. This change adds only its entries. The three format changes ship in one release, so each user rebuilds every partition once.
- `name_class`, the AC-17 class-kind set, and the containment loop of `file_partition` take edits from both node-kind changes. The merge is the union, with schema first. The `EdgeKind` byte order holds for any merge order: `ANNOTATES` < `CALLS`.

## Sources

- `crates/gg-extract/src/lang/markdown.rs` (`class_def`, `heading_name`), `crates/gg-extract/src/lang/rst.rs`, `crates/gg-extract/src/defs.rs` (`push_simple_class_def`, `qn_safe_segment`), `crates/gg-extract/src/lib.rs` (`extract_with`).
- `crates/giraph/src/graph/build.rs` (`file_partition` containment loop, `Part::add` merge rule).
- `crates/giraph/src/serve/mod.rs` (`call_once`, `view_block`), `crates/giraph/src/view.rs` (`Base`), `crates/giraph/src/repo/tree.rs` (`GitTree`), `crates/giraph/src/watch/overlay.rs` (`Overlay::blob`, `clean`, `on_disk`), `crates/giraph/src/embed/run.rs` (`GitTree::open(...).blob`), `crates/giraph/src/embed/model.rs` (`embed_text`), `crates/giraph/src/graph/build.rs` (`read_blob`, `MAX_FILE_BYTES`, `hash16`).
- `tree-sitter-rst` 0.2.0 `node-types.json` (`section`, `title`, `adornment`); `third_party/grammars/markdown/parser.c` (`section`, `atx_heading`, `setext_heading`).

## Review outcome

TLA+ result: `design.tla` with `design.cfg` (`Check`, `ClearOnReject`, and `CleanRead` set to TRUE; `MaxV = 2`). SANY (the TLA+ parser) gives no error. TLC gives no error: 938 states generated, 198 distinct, depth 9. `TypeOK`, `TextMatchesSpan`, and `NoSpuriousError` hold. With the D6 data flow of the first draft (all three constants FALSE), `TextMatchesSpan` fails in 5 states. With only `Check = FALSE`, it fails in 6 states. With `ClearOnReject = FALSE` or `CleanRead = FALSE`, `NoSpuriousError` fails.

Findings:

1. `get_text` can return wrong text as correct (major). Fixed: D6 step 1 builds the working id set after `Overlay::new` accepts the records. Step 6 reads a working file through `watch::overlay::Overlay`. Step 8 compares the hash with the File node and returns the "changed since the last watcher cycle" error on a mismatch. The fix reuses `Overlay` with a one-path dirty set, so no new read function is necessary. The spec delta and `tests/serve.rs` cover the edit race and the rejected `WORKING.jsonl`.
2. `repo::read::blob_at` lets a path inject a `cat-file` request (major). Fixed: D6 adds no `blob_at`. A committed file goes through `GitTree::blob`, as in `embed/run.rs`, with one cached `GitTree` per `graph_source`. Step 4 rejects every ASCII control character, and the spec delta says so.
3. One comment node per `//` line cuts a multi-line rationale (major). Fixed: D3 step 3 groups adjacent comment lines that start their lines. The span and the hash cover the group. The spec says "the span of its comment group", with a three-line `// SAFETY:` scenario.
4. The lead rule accepts a def nested in a non-def statement (minor). Fixed: D5 accepts a lead candidate only at or before the start line `B` of the first real child of `S`. The spec and an `impl` fixture cover it.
5. A statement kind with `comment` in its name gives notes (minor). Fixed: D3 step 2 requires `node.is_extra()`. A SQL `COMMENT ON` fixture covers it.
6. Two owners of the span-to-lines rule (minor). Fixed: `graph::model::span_lines` owns it, and `embed_text` and `text_of` call it. Task 4.2 records the move.
7. The "No TLA+ model" section and task 1.2 are out of date (minor). Fixed: the section "TLA+ model" points to `design.tla` and `design.cfg` with the three controls. Task 1.2 refers to the model run.

Cross-change items:

- Shared fingerprint mechanism. Fixed: `add-schema-and-package-nodes` owns it and lands it first. This change adds only `("notes", notes::VERSION)` (section "Composition").
- `add-http-mcp-transport` must name `get_text`, its path check, and its hash check in its threat model. Recorded in Risks. That change owns the edit.
- Analysis changes and the new kinds. Recorded in Risks. `add-orientation-report` and `add-graph-exports` own their kind lists.
- Merge order with `add-schema-and-package-nodes`. Fixed: schema first, union merge (section "Composition").

Implementation model: Opus. The `get_text` data flow must keep the order of the overlay check, the read, and the hash check against the watcher. The comment-group and lead rules must stay deterministic across grammars.

Dependencies: `add-schema-and-package-nodes` must merge first. It owns the fingerprint mechanism, `Table` and `View` (note targets), and the first edits of `name_class` and the AC-17 class-kind set.

## Implementation deviations

1. The `File` node picks the disk read, not the node (D6 steps 1 and 6). `graph::diff` re-adds only the nodes that changed. So an unchanged node of an edited file is not in the working delta, while its file changed. The node rule of the first draft then reads the blob at `graph_source`, and the hash check fails at each call until the next commit. The implementation reads the working tree file when the applied working delta adds the `File` node of `n.file`. A `File` node changes exactly when the bytes of its file change, so the read source and the hash of step 8 agree. The hash check stays, so no byte of another version leaves the server. The spec delta says "the `File` node of the node file". The TLA+ model keeps the node-level predicate: it has one file with one node, and an edit moves the node span, so the node and its File node change together and the two predicates agree. `TextMatchesSpan` depends only on `Check`, which compares the hash of the bytes read with the File node whatever the read source is. The read source changes only `NoSpuriousError`, and `tests/serve.rs` covers the case that the model cannot express (an unchanged node of an edited file).
2. A heading with an empty name is no heading for the outline (D2). It gives no def, it ends no span, and it is no parent. So the span of the named parent holds its sub-headings, and the `CONTAINS` lookup by span finds the parent.
3. The `CONTAINS` lookup of D2 falls back to `DEFINES` from the Module node when no Section of the parent QN holds the start line of the child. The outline rule makes this case impossible; the fallback keeps every Section reachable.
4. The Markdown block grammar parses `<!-- ... -->` as an `html_block`, which is not an extra node. So a Markdown HTML comment gives no note. This is the case "a row with another name gets no notes" of Risks. A fixture records it.
5. `watch::overlay::Overlay` gets `into_head`, so `get_text` gives the cached `GitTree` back after a read through the watcher overlay.
6. Withdrawn by the pre-merge review: this change adds no `repo::read::blob`. `add-document-ingest` (its item C2) adds it with its first caller.

## Pre-merge review

The pre-merge review (Opus) gave two major findings and six minor findings. Each outcome follows.

1. `get_text` reads a working file from the wrong directory (major). Fixed. `Server::get_text` gets `top` from `watch::worktree_top`, the owner that the watcher and `view.rs` use, and gives it to `Overlay::new` (D6 step 6). A second `Overlay` constructor that takes a `GraphRepo` is discarded: the watcher already holds `top`, so the constructor would have one caller. `tests/serve.rs` opens a second session in a subdirectory of the source and reads a file of the working delta. That case failed before the fix with "not in the source tree".
2. Implementation deviation 1 has no test (major). Fixed. `get_text_against_the_working_delta` re-adds only the File node of `a.py` after an edit below `f`, and `get_text(f)` returns the disk text. With the node-level predicate, the case fails with "changed since the last watcher cycle". The model note is in deviation 1.
3. Two owners of the span-to-lines rule (minor). Fixed. `gg_extract::span_lines` in `defs.rs` is the one owner. `lines_hash` uses it, and `line_range` is removed. The giraph copy is removed, and `embed_text` and `text_of` call `gg_extract::span_lines`. Every span that `gg-extract` hashes is inside its file, so the bytes do not change. D6 and the seam table name the new owner.
4. The spec does not match deviation 2 (minor). Fixed. The Section requirement says "the next named heading", and says that an empty heading gives no section, ends no span, and is no parent. The scenario "Empty heading" and a fixture cover the probe of the review.
5. `repo::read::blob` has no caller (minor). Fixed: removed with its test. Deviation 6 records the withdrawal.
6. The `is_extra()` guard has no test in the default build (minor). Fixed. The Kconfig row is in the default build, and its `comment "..."` entry is a statement with `comment` in its kind that is not an extra. The fixture `kconfig_comment_entry_is_no_comment_node` fails when the guard is removed. A `#` comment in the same fixture gives a note, so the row runs the scan.
7. The lead rule crosses blank lines and inner doc comments (minor). Fixed. A blank line between the group and the next sibling disables the lead rule. A Rust inner doc comment takes the holder rule only. The rule uses the `inner_doc_comment_marker` child, not the text: a C++ Doxygen `//!` documents the next member. D5 and the spec say so, with two scenarios. `notes::VERSION` is 2.
8. Tests are missing for D6 errors and D8 recipes (minor). Fixed. `get_text_against_the_working_delta` covers "over 1 MiB" and "outside its file". `rationale_recipes_end_to_end` runs `impact` with `kinds: ["ANNOTATES"]` and `depth: 1`, then `get_text` of the note, then `file_graph` with `edge_kinds: ["ANNOTATES"]`, through the MCP server.
