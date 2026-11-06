## Why

A Perl call through a package path records its callee as the full path text: `Util::helper(1)` gives `Util::helper` and `Foo::Bar::baz(2)` gives `Foo::Bar::baz`. The query layer matches an unproven edge by its last `.`-segment, so a `::` path never matches the function name, and the MCP tools `callers` and `impact` miss every such call site. A reference passed as a value (`\&Util::cb`) records the usage `Util::cb`, which matches nothing either. A method call `Foo::Bar->make()` already records `make`.

## What Changes

- The callee of a `function_call_expression` or an `ambiguous_function_call_expression` whose `function` text holds `::` is the text after the last `::`: `Util::helper(..)` and `Foo::Bar::baz(..)` give `helper` and `baz`, the same as a bare `helper(..)`. The callee of a `method_call_expression` whose `method` text holds `::` is cut the same way: `$self->SUPER::init(..)` gives `init`. A last segment that is a keyword of the generic table records nothing, as its bare form does: `SUPER::new`, `Cache::delete`, and `Foo::import` record no call.
- A code reference `\&Util::cb` passed as an argument records the usage `cb`.
- The `perl` row version goes up by one. The engine fingerprint changes and the next delta re-extracts every Perl file.
- No parity pin changes: no Perl pin holds a `::` callee or usage. `PORTING.md` records the deviation under the Perl row of batch B3.
- A fixture test in `crates/gg-extract/tests` pins the callee and usage rows.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Perl package calls".

## Impact

- `crates/gg-extract`: `src/lang/perl.rs` (a `callee_first` hook, the `node_calls` hook, the version bump), `PORTING.md`, a new `tests/perl_package_calls.rs`.
- `crates/giraph`: no change.
- Not in this change: a Perl resolver, Class nodes for `package`, and INHERITS edges for `use parent` or `@ISA`. The Perl row has no class node types, so there is no node to start an edge from.
