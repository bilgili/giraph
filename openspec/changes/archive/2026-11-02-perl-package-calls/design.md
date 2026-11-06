## Context

The Perl hooks (`src/lang/perl.rs`) set a `callee` hook: the `method` field, else the `function` field, else the first child, filtered by `is_identifier_callee`, which accepts `[A-Za-z0-9_]` and `::`. A `node_calls` hook records a `\&name` argument as a usage with the text of the `[A-Za-z0-9_:]` run.

The generic `calls::callee_from_fields` runs before the `callee` hook and accepts a `function` field of kind `function`. In the vendored tree-sitter-perl grammar (`ts-parser-perl` 1.2.1), a `function_call_expression` and an `ambiguous_function_call_expression` have the fields `function` and `arguments`, and the `function` node has the kind `function`. Its text is the whole path (`Util::Helper::go`); the grammar does not split it. The node can hold children for a dereference (`&$code`, `&{...}`), which the identifier filter rejects. So the generic branch returns `Util::Helper::go` and the Perl `callee` hook never sees the call. A `method_call_expression` has the fields `invocant` and `method`; the `method` is a bareword or a `scalar`, and the generic `method` branch returns its text, so `$self->SUPER::new(..)` gives `SUPER::new` and `$o->Pkg::m()` gives `Pkg::m`.

## Goals / Non-Goals

**Goals:**
- A package-qualified call gives the same USAGE name as a bare call.
- A package-qualified method call gives the same USAGE name as a bare method call.
- A package-qualified code reference gives the same USAGE name as a bare one.
- One owner: the Perl hooks own the Perl spelling.

**Non-Goals:**
- A Perl resolver.
- INHERITS edges for `use parent`, `use base`, and `@ISA`. The row defines no Class nodes, so the builder has no source node. A later change can add `package` as a Class and the inheritance edge together.
- A call through a variable (`&$code(..)`, `$obj->$name(..)`). The `function` and `method` nodes then hold a `scalar` or a dereference; the hook declines and the generic path records the raw text, as before.
- A call with a leading `&` (`&Util::f(..)`). Its `function` text holds the `&`, so the hook declines and the call keeps the text `&Util::f`, as a bare `&f(..)` keeps `&f`. A later change can strip the `&` for both.

## Decisions

### D1. A `callee_first` hook cuts the path at the last `::`

`perl.rs` sets `callee_first`, because the generic branch accepts the `function` kind and a later `callee` hook cannot change its result. For a `function_call_expression` or an `ambiguous_function_call_expression`, the hook reads the `function` field; when `is_identifier_callee` accepts its text, the hook returns the text after the last `::` (`Util::helper` gives `helper`, `Foo::Bar::baz` gives `baz`, `helper` gives `helper`). For a `method_call_expression`, the hook reads the `method` field and returns its text after the last `::` (`SUPER::new` gives `new`, `Pkg::m` gives `m`, `make` gives `make`). Every other node, and a `function` or `method` text that the filter rejects, gives `None`, so the generic path and the existing `callee` hook run as before.

The hook returns the name before `callee_allowed` runs, so the keyword table still filters the result. The Perl row uses the generic table, which lists `new` but not `say`: `$self->SUPER::new(..)` records nothing, as `Foo->new()` already does, and `CORE::say(..)` records `say`, as a bare `say(..)` does.

A text cut is the only source: the grammar gives the path as one leaf. `is_identifier_callee` limits the text to identifier characters and `::`, so the cut is safe.

Discarded: a change in the `callee` hook. It runs after the generic branch, which already returned the path text.

### D2. A code reference names its last segment

The `node_calls` hook changes the same way: the `[A-Za-z0-9_:]` run of a `\&name` argument is cut at the last `::`. `\&Util::cb` gives `cb`.

### D3. Version

`perl::SPEC.version` goes up by one from its value at the time the change lands. The plugin version enters the engine fingerprint, so the next delta re-extracts every Perl file.

### D4. Deviation record and tests

- No parity pin changes. The Perl pins are bare names and a `no .` rule. `PORTING.md` gets a "Deliberate deviations" entry under the Perl row of batch B3: the callee and the code reference of a package path are the last segment, where upstream keeps the path.
- `crates/gg-extract/tests/perl_package_calls.rs`: one source with a bare call, a `Util::helper` call, a `Foo::Bar::baz` call without parentheses, a `Foo::Bar->make` method call, a `$self->SUPER::init(@_)` call, a `$self->SUPER::new(@_)` call (a keyword, so no call), a `$obj->m` call, a `CORE::say` call, and `apply(\&Util::cb, @xs)` and `apply(\&cb, @xs)`. The test compares the `(callee, enclosing)` rows and the `(usage, enclosing)` rows with literal expected vectors.

## No TLA+ model

No TLA+ model: this change adds one text cut to two pure per-file hooks. It has no state machine, no concurrency, and no ordering between steps.

## Risks / Trade-offs

- [`helper` from `Util::helper` can match a sub `helper` of another package by name] → The same holds for a bare call today.
- [`new` from `SUPER::new` joins the frequent names] → The same holds for `Foo::Bar->new` today.
- [The fingerprint change forces one full re-extraction of Perl files] → Expected; the delta logic handles it.
