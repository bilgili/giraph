# Notes: node-key-collisions

## Embedded scripts (design D3)

The overload rule is in `TS_BASE` of `lang/typescript.rs`. The rows `typescript`, `tsx`, and `arkts` take it. The embedded-language walker extracts a `<script lang="ts">` block with the `typescript` row. So the rule also changes the output of `html`, `vue`, `svelte`, and `astro`. Before the change, a block with two signatures and one implementation gave three definitions. After the change, it gives one. The test `embedded_typescript_script_uses_the_rule` in `crates/gg-extract/tests/ts_overload_sets.rs` pins this for each host. The four host row versions go from 5 to 6. The `javascript` row has no `function_signature` and does not take `TS_BASE`, so its version stays 6.

## The base of the old engine (task 3.3)

The current engine cannot write the graph of the old engine. So `crates/giraph/tests/fixtures/node_keys_old_base.delta` holds the root delta that the engine at commit `2c7ceab` (giraph 1.0.1, `go` row version 2) wrote for the test tree. The test `old_base` in `crates/giraph/tests/node_keys_index.rs` asserts what the fixture holds: the flat QNs `util.Bump`, `util.Grow`, and `util.Edit`, and one `util.Bump` node with the span 7 to 9.

## Result of the lineage (design D4)

The delta of the new engine against that base gives `RENAMED_FROM` edges to exactly two Method nodes: `util.Widget.Bump` to `util.Bump`, and `util.Widget.Grow` to `util.Grow`. `util.Box.Bump` gets no edge, because it is not the payload of the merged node. `util.Widget.Edit` gets no edge, because the commit edits it. `a.T.Same` and `b.T.Same` get no edge, because their text is equal. A git rename of the file in the same commit gives the same two method edges: the first lineage case pairs the File, the Module, the types, and the fields, and no method. The result agrees with the TLA+ model.

## History by name

The test calls `giraph::history::diff`, the comparison that `history` uses for each commit. For `util/util.go`, the removed nodes named `Bump` are `util.Bump`, and the added nodes are `util.Box.Bump` and `util.Widget.Bump`. The flag `engine_changed` is true. `history::items_of` filters this result by name. It also pairs a removed node and an added node with one `(kind, short_qn)` in two files as a move. The short QNs `Bump` and `Widget.Bump` differ, so no move occurs here. So the test does not run a full `history` call on a graph repository.

## Fixture regeneration

The fixture is delta format v1 (JSONL). To make it again, build giraph at commit `2c7ceab`. Commit the three test files in a scratch git repository. Run `giraph index <repo> -o node_keys_old_base.delta`. Set the header `source_sha` to forty zeros. The fixture stays valid while the codec decodes format v1. The doc comment of `OLD_BASE` in `crates/giraph/tests/node_keys_index.rs` gives the same steps.

## Body hash of an overload set (review item 1)

The body hash of the node of a set covers the bytes from the start of the first member to the end of the last member (`defs::range_hash`, the form of `defs::body_hash`). Before this fix, the hash covered only the kept member. An edit of another signature then changed only a `TYPE_REF` edge. `commit_changes` and `history` missed the edit, the embedding key stayed the same while the embedding text changed, and the second lineage case compared one member only. The tests `edit_of_a_signature_changes_the_def` (`crates/gg-extract/tests/ts_overload_sets.rs`) and `edit_of_an_overload_signature_is_a_change` (`crates/giraph/tests/node_keys_index.rs`) pin the fix.
