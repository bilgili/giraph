## Why

giraph records one `USAGE` edge for each call that it cannot prove. The `to_name` of the edge is the callee text. The query layer matches an unproven edge by the text after the last `.` of that name.

A probe of nine languages with giraph 1.0.1 found three defects in the callee text:

1. **A method call on a call result records source code.** Python records `os.path.join("a", "b").strip`, Java records `Paths.get("a", "b").toString().trim`, C++ records `std::string("a").append("b").substr`, TypeScript and JavaScript record `path.join("a", "b").trim`, and Kotlin records `f().g`. The graph of the Python repository `skinny` has 2,212 such `USAGE` edges. The archived change `rust-method-chain-callees` fixed this form for Rust and named the other rows as open.
2. **A call through a pointer never matches.** C++ `p->bump()` records `p->bump` and `this->bump()` records `this->bump`. The text has no `.`, so `callers` of `bump` with `include_unproven` finds neither call. A call `w.grow()` matches. C has the same form (`s->ops->read()`), and Kotlin records `w?.bump`.
3. **A parameter passed as an argument records a `USAGE`.** `callees` of the Python function `plan_bringup` lists `args`, `prog`, and `persisted`, which are its own parameters. The answer costs more tokens than the body of the function.

## What Changes

- The Rust rule of `rust-method-chain-callees` becomes one shared rule in `calls.rs`. Each row gives the rule the node kinds of its grammar.
- The rows `python`, `typescript`, `tsx`, `arkts`, `javascript`, `java`, `c`, `cpp`, `cuda`, and `kotlin` use the shared rule. The callee of a method call on a name chain is the chain, joined by `.` with no white space. The callee of a method call on any other receiver is the method name.
- A pointer access and a safe call join with `.`: `p->bump()` gives `p.bump`, and `w?.bump()` gives `w.bump`.
- A call whose receiver the rule dropped carries a flag. The resolvers prove no target for it. Without the flag, the bare method name `strip` would be proven to a function `strip` of the module.
- For `python`, an argument that is a bare name of a parameter of an enclosing function records no `USAGE`.
- The row versions of `python`, `typescript`, `tsx`, `arkts`, `javascript`, `java`, `c`, `cpp`, `cuda`, and `kotlin` and the versions of both resolvers go up. The rows `html`, `vue`, `svelte`, and `astro` go up too, because their embedded scripts use the JavaScript rule. The Rust output does not change.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: two new requirements: "Member call callees" and "Parameters as arguments".

## Impact

- `crates/gg-extract`: `src/calls.rs` (the shared rule and the flag), `src/facts.rs` (the call field), `src/resolve.rs` (no proof for a flagged call), `src/lang/rust.rs` (the hook calls the shared rule), `src/lang/{python,typescript,java,kotlin}.rs` and `src/lang/c_family.rs` (the row tables, the version bumps of their rows), `src/usages.rs` (the parameter rule), `PORTING.md`, new fixture tests.
- `crates/giraph`: no code change.
- The engine fingerprint changes once. The next delta extracts every file of these rows again.
- Not in this change: C#, PHP, Scala, and Swift. No probe of their chains exists yet.
