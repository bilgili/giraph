## Context

A node key is the kind, the file, the QN, and the signature of a definition. Two definitions with one key merge into one node with the union of their spans (requirement "Node key uniqueness").

Two places compute the QN of a Go method today:

- `b4_common::receiver_method` runs for the definition of a `method_declaration`. It sets the label `Method` and sets `def.parent` to the QN of the receiver type. It does not change `def.qn`, so the QN stays `<scope>.<name>`.
- The unified walk computes the enclosing QN of each call with the generic `compute_func_qn`, which gives `<scope>.<name>` too. The `go` row has no `func_qn` hook. `graph/build.rs:299-305` maps the enclosing QN of a call to a Function or Method key, and falls back to the Module node when no key has it.

So a change of only `def.qn` would move every call inside a Go method to the Module node.

`lang/typescript.rs` lists `function_signature` as a function node type. Each overload signature of a function is a definition with its own signature text, so each is a node. `resolve::def_val` returns no value when the definitions of one QN give more than one key. The probe shows which forms collide: a `function_signature` with a `function_declaration` of one name in a module, in a namespace, as an ambient declaration, and in a `.d.ts` file. A class method with overloads is already one node. An abstract signature and an interface member give no Method node.

The rename lineage compares the removed and the added nodes of a delta. Its only reader is `history.rs:288-307`, which reads the `RENAMED_FROM` edges of File nodes.

## Goals / Non-Goals

**Goals:**
- One node for each Go method, with its calls on that node.
- One node for each TypeScript function overload set, so that a call of it can be proven.

**Non-Goals:**
- Overloads of Java, C++, and C#. Their nodes differ by signature, and these rows have no resolver.
- TypeScript class, abstract, and interface members. They do not collide.
- A node for each overload signature. An agent reads the signatures in the source.
- The collisions that the proposal lists under "Not in this change".

## Decisions

### D1. Go: one helper gives the QN of a method

`b4_common.rs` gets `go_method_qn(ctx, node)`. For a `method_declaration` with a receiver type name it gives `<QN of the receiver type>.<name>`. The receiver type name comes from `go_receiver_type_name`, which already strips the pointer star and the type parameters. `go_receiver_type_name` also reads a parenthesised receiver type (`(w (*T))`). With no receiver type name, it gives `<scope>.<name>`, as today. The function that builds a definition returns the QN after the `func_def` hook ran, so a caller never sees the flat name.

Two callers use the helper, so the definition and the walk cannot drift:

- `receiver_method` sets `def.qn` from it. `def.parent` is unchanged.
- A new `func_qn` hook of the `go` and the `templ` rows returns it for the unified walk.

A method whose receiver type is in another file of the package gets the same form. The QN of a type depends only on the scope of the file and the type name, and a Go package is its directory.

The requirement "Definition scope" gives the prefix of the definitions of a file. A Go method keeps that prefix; the receiver type is one more segment after it, as the type of a Rust `impl` method is.

Discarded: put the receiver type in the signature. The key would be unique, but `search_nodes` and the outline would still show two methods with one QN.

### D2. TypeScript: one node for a function overload set

An overload set is a run of sibling statements in one scope (a module, a namespace, or an ambient block) that declare one function name with `function_signature` or `function_declaration` nodes. The run looks through `export_statement`, `ambient_declaration`, and comments. The set gives one definition:

- With a `function_declaration` that has a body, the definition is that declaration.
- With no body in the set (an ambient declaration, a `.d.ts` file), the definition is the first signature.

The start line of the definition is the first line of the set, and its span is the union of the spans of the set. Its body hash covers the bytes of the whole set, from the first member to the last. So an edit of any member changes the node: `commit_changes` and `history` see it, the embedding key changes with the text, and the rename lineage compares the whole set. Its type references are the union of the type references of the members. The implementation signature is often `(a: any)` and names no type, so only the union keeps the `TYPE_REF` edges of the overloads.

The rule lives in the shared TypeScript hooks: the `def` hook skips each member that is not the one kept, and the `func_def` hook sets the first line and adds the type references. The `tsx` and `arkts` rows use the same hooks.

Discarded: make `def_val` accept several keys of one QN and pick the implementation. The graph would keep three nodes for one function, and each query tool would need the same pick.

### D3. Versions

The row versions of `go`, `templ`, `typescript`, `tsx`, and `arkts` each go to one above their value at the time of the merge. The rows `html`, `vue`, `svelte`, and `astro` extract a `<script lang="ts">` block with the `typescript` row, so the fold changes their output too, and their versions go up by one.

A generator implementation (`function f(): G;` followed by `function* f() {}`) does not join a set, because a generator declaration is not a member kind. That is a known limit.

### D4. Rename lineage at the upgrade

The first delta after the upgrade extracts every Go file again. Each Go method is then one removed node and one added node. The model below gives the result of the lineage rules for that delta:

- The first lineage case (same file suffix) pairs no Go method, also with a git rename in the same commit. The name inside the file changes from `Bump` to `Widget.Bump`.
- The second case (same text) gives a method a `RENAMED_FROM` edge exactly when the commit does not edit it, it is the payload of its old node (the member with the lowest start line), and its text is unique among the removed and among the added nodes of the delta.
- So a merged member that is not the payload (`Box.Bump` in the example) gets no edge, and neither do two byte-identical methods in two packages.

No tool reads these edges: `history` reads the `RENAMED_FROM` edges of File nodes only. A `history` call by name shows the upgrade commit as a removal and an addition with `engine_changed: true`. The edges cost delta size at that one commit. `PORTING.md` and `CHANGELOG.md` say so.

### D5. Tests

- `crates/gg-extract/tests/go_method_names.rs`: two types with one method name in one file, a pointer receiver, a generic receiver, a method whose type is in another file, and a call `w.Bump()` inside `func (w *Widget) Grow()`; the test pins the enclosing QN of that call.
- `crates/gg-extract/tests/ts_overload_sets.rs`: a function with two overloads and an implementation, the same in a namespace, an exported set, an ambient set with no implementation, a `.d.ts` set, two signatures with equal text, and a class method with overloads (one node, as today). The test pins the first line, the span, and the type references.
- `crates/giraph/tests/index.rs`: a TypeScript fixture where `a.ts` imports an overloaded function and calls it (a `CALLS` edge), and a Go fixture where a method calls another method (a `USAGE` edge from the Method node, not from the Module node).

## TLA+ model

`design.tla` and `design.cfg` model the rename lineage at the upgrade commit: a base fold of the old engine, a delta of the new engine, user edits, and a git rename in the same commit. The design review wrote the model and ran TLC: 210 distinct states, no error for `Case1PairsNoMethod`, `OneEdgePerNode`, `LineageExactly`, and `CrossLinkOnlyByCopy`. D4 states the result.

Two properties do not hold, by design of the lineage rules: every unedited method keeps a lineage edge (the merged member that is not the payload gets none), and no lineage edge joins two different methods (an upgrade commit that also swaps two byte-identical bodies joins them). Both concern only the upgrade commit and only edges that no tool reads.

## Risks / Trade-offs

- [Each Go method gets a new id] → A stored id of an older graph no longer finds the node. The tools give the error "unknown node" with the id.
- [The upgrade commit shows each Go method as removed and added in `history`] → The items carry `engine_changed: true`.
- [The fingerprint change forces one full extraction of five rows] → Expected; the delta logic handles it.
