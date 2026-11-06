## Context

In tree-sitter-rust 0.24.2, a method call is a `call_expression` whose `function` field is a `field_expression`. A `field_expression` has the fields `value` (the receiver) and `field` (a `field_identifier` or an `integer_literal`). With a turbofish, the `function` field is a `generic_function` whose `function` field is the `field_expression`.

The `callee_first` hook of `src/lang/rust.rs` runs before the generic branch. Today it gives `None` for a `field_expression` without a turbofish. Then `calls::callee_from_fields` records the full text of the `field_expression`. With a turbofish, the hook itself gives that text. The Rust row has no resolver, so `graph/build.rs` turns every Rust call into a USAGE edge with the callee text as `to_name`.

The query layer matches an unproven edge by name: `to_name` is the name, or `to_name` ends with `.` and the name (`query::unproven_to`). Both `a.trim` and `trim` match the name `trim`.

## Goals / Non-Goals

**Goals:**
- Each call of a Rust method chain records its method name, or no callee. It never records source text.
- One owner: the Rust `callee_first` hook owns the Rust method callee.

**Non-Goals:**
- A Rust resolver. The callee stays an unproven name target.
- The other rows (PHP, C#, Scala, Python). Each row has its own grammar and its own hook.
- A new shape for the callee of a method call on a name chain. It keeps the `recv.method` text that the change `rust-qualified-calls-and-impls` kept, without white space.

## Decisions

### D1. A receiver that is not a name chain gives the method name

The hook reads the `function` field, through a `generic_function`. For a `field_expression`, it checks the `value` field. A name chain is one of these nodes:
- an `identifier` or `self`;
- a `scoped_identifier` whose `path` is absent, or is an `identifier`, `self`, `crate`, `super`, or such a `scoped_identifier`;
- a `field_expression` whose `value` is a name chain.

A path through a type is no name chain. In tree-sitter-rust, the `path` of a `scoped_identifier` can be a `bracketed_type` (`<T as Tr>::X`), a `generic_type` (`Vec::<u8>::X`), or a `metavariable`. Their text can hold `(` (`Foo::<fn(u8)>::X`), and without white space it is wrong (`<TasTr>::X`).

When the `value` is a name chain, the hook joins the chain text and the `field` text with `.` (`self.x.y`, `Foo::BAR.m`). The hook builds the chain text from its parts. The first part is the text of an `identifier`, `self`, or `scoped_identifier` without white space. Each `field_expression` adds `.` and its `field` text. On one line, this is the same text as today. On several lines, the hook removes the line breaks, the indent, and the comments (`f.defs\n    .iter` becomes `f.defs.iter`).

When the `value` is any other node, the hook gives the text of the `field` field (`trim`, `len`). When the `field` is absent or empty in an error tree, the hook gives an empty callee, and the keyword filter drops it. The generic branch does not run for a `field_expression`, so it cannot record the source text.

A `field` text and a name chain text hold no `(` and no white space. A comment inside a path (`a::/*c*/b`) stays in the text. This case is rare, and the change accepts it.

The method name goes through the keyword filter of the row, as every callee does. `OpenOptions::new().write(true)` records no callee, because `write` is a keyword of the Rust row. The rule for a path call already does the same: `io::write(s)` records no callee. Other keywords of the row that are also common method names are `format`, `print`, `test`, `warn`, `allow`, and `deny`.

This loses a match. Today the text `OpenOptions::new().write` matches the name `write` by the `.` suffix rule. A method call on a name, `file.write(..)`, keeps the text `file.write` and its match. In the giraph repository, the loss is 12 USAGE edges, all `write`. The change accepts this loss. Adding `write` to `resolvable_builtins` is no fix, because the `write!` macro then records a call again.

Discarded: give the method name for every method call. The edges still match a name query, but a dotted query (`entries.clear`) no longer matches. It also drops the receiver text that a future resolver can use.

Discarded: a fix in the generic `calls::callee_from_fields`. That branch is a port of upstream, and the parity tests pin its output for every row. The field names and the name chain nodes differ for each grammar. A per-row hook is the seam that the earlier changes use (`rust-qualified-calls-and-impls`, `callee-type-arguments`, `cpp-qualified-calls-and-bases`).

When a second row (PHP, C#, Scala, or Python) gets the same rule, move the rule into one helper in `calls.rs` that takes the node kinds and field names of each grammar.

### D2. Version

`rust::SPEC.version` goes from 3 to 4. `rustai::SPEC.version` goes from 2 to 3, because the `rustai` row uses the Rust hooks. The plugin version is part of the engine fingerprint. The fingerprint is engine-wide, so the next delta extracts every file again.

### D3. Tests

- No parity pin changes. No Rust parity case has a method call on an expression that is not a name chain.
- `tests/rust_paths_and_impls.rs` gets three new rows: `xs.iter().map(..)` now gives `map`, which has no `.`.
- `crates/gg-extract/tests/rust_method_chains.rs`: one source with a chain on a path call, a chain on a name, a field chain, an index, an `await`, a `?`, a turbofish call, a parenthesised receiver, a macro receiver, a literal receiver, a tuple field, a keyword method, a name chain on several lines with a comment, a turbofish method on a call result, the path heads `Self`, `crate`, and a primitive type, a nested tuple field, and paths through a type. The test compares the `(callee, enclosing)` rows with a literal expected vector. It also checks that no callee holds `(`, `[`, `"`, `!`, `?`, or white space. The `rustai` row gives the same rows.

## No TLA+ model

No TLA+ model: this change adds one branch to a pure per-file hook. It has no state machine, no concurrency, and no ordering between steps.
