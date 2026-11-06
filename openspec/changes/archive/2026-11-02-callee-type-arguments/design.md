## Context

`calls::callee_from_fields` records a `function` field of kind `identifier`, `member_access_expression`, `field_expression`, and similar as its full text, and a `template_function` as its `name` field. A `generic_name` (C#) and a `generic_function` (Scala) match no branch, so a call whose function is one of them records nothing, unless a `callee` hook catches it. The C# hooks set no `callee`. The Scala `callee` hook handles `instance_expression` and operator calls only.

In tree-sitter-c-sharp 0.23.5, an `invocation_expression` has the fields `function` and `arguments`. The `function` is an `identifier`, a `generic_name`, a `member_access_expression`, or another expression. A `member_access_expression` has the fields `expression` and `name`; the `name` is an `identifier` or a `generic_name`. A `generic_name` has no fields; its children are an `identifier` and a `type_argument_list`.

In tree-sitter-scala 0.25.0, a `call_expression` has the fields `function` and `arguments`. A `generic_function` has the fields `function` and `type_arguments`; its `function` is an `identifier`, a `field_expression`, or another expression.

## Goals / Non-Goals

**Goals:**
- A call with type arguments records the callee the same call without them records.
- One owner per language: the C# hooks and the Scala hooks own their spelling.

**Non-Goals:**
- Swift. The head kinds of `Foo<Int>.bar()` and `generic<Int>(4)` are not verified; a later change owns them.
- A resolver for either language.
- The `expression` part of a C# member access. `A.B<int>.C()` keeps `A.B<int>.C`; its last `.`-segment is `C`, which the query layer matches.

## Decisions

### D1. C#: a `generic_name` gives its `identifier` child

`csharp.rs` sets `callee_first`. For an `invocation_expression`, the hook reads the `function` field:

- a `generic_name` gives the text of its `identifier` child (`Helper<int>` gives `Helper`);
- a `member_access_expression` whose `name` is a `generic_name` gives `expression text` + `.` + the `identifier` child of the `name` (`Enumerable.Empty<string>` gives `Enumerable.Empty`);
- every other kind gives `None`, so the generic path runs as before.

The `identifier` child is the right source, not a cut at `<`: the grammar names it, and a cut would also hit a `<` inside the `expression` part.

### D2. Scala: a `generic_function` gives the callee of its `function` field

`scala.rs` sets `callee_first`. For a `call_expression` whose `function` is a `generic_function`, the hook reads the `function` field of the `generic_function`: an `identifier` gives its text (`foo`), a `field_expression` gives its text (`Mem.make`), and every other kind gives `None`. A `call_expression` whose `function` is not a `generic_function` gives `None`. The existing `callee` hook for `instance_expression` and operators is unchanged, because it runs later for the nodes the new hook declines.

### D3. Versions

`csharp::SPEC.version` and `scala::SPEC.version` go up by one from the value at the time the change lands. The plugin version enters the engine fingerprint, so the next delta re-extracts every file of these rows.

### D4. Tests

- No parity pin changes. `tests/parity_b2_hooks.rs` pins C# usages with `Gen<int>` reduced to `Gen` already, and no Scala pin has a type argument on a callee. `PORTING.md` gets a "Deliberate deviations" entry under the C# and Scala rows of batch B2: a callee with type arguments records the callee without them, where upstream keeps the arguments or records nothing.
- `crates/gg-extract/tests/csharp_type_arguments.rs`: a bare call, `Helper<int>(..)`, `Enumerable.Empty<string>()`, `A.B<int>.C()`, and `obj.M()`. The test compares the `(callee, enclosing)` rows with a literal expected vector.
- `crates/gg-extract/tests/scala_type_arguments.rs`: a bare call, `foo[Int](..)`, `Mem.make[Int]()`, `pkg.util.go(..)`, and `new Foo[Int]()`. The test compares the rows the same way.

## No TLA+ model

No TLA+ model: this change adds one hook branch per language to pure per-file functions. It has no state machine, no concurrency, and no ordering between steps.

## Risks / Trade-offs

- [`Helper<int>(..)` was invisible and now records a USAGE] → More unproven callers for generic helpers. The same holds for bare calls today.
- [The fingerprint change forces one full re-extraction of C# and Scala files] → Expected; the delta logic handles it.
