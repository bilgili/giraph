## Why

giraph records one USAGE edge for each Rust call that it cannot prove. The `to_name` of that edge is the callee text. For a method call, the Rust hooks give no callee, so the generic branch records the full text of the `field_expression`. When the receiver is the result of a call, that text is source code: `String::from_utf8_lossy(&out.stdout).trim` and `String::from_utf8_lossy(&out.stdout).trim().to_owned`. No node has that name, so the edge never matches. The edges add noise to the `file_graph`, `callers`, and `impact` answers.

A full index of the giraph repository at `5f39670` has 5193 Rust USAGE edges with a `(` in `to_name`.

## What Changes

- The Rust callee of a method call whose receiver is not a name chain is the method name. A name chain is an identifier, `self`, a path whose parts are only names, or a field access on a name chain. `a.b().c()` gives the callees `a.b` and `c`. `xs[0].len()` gives `len`. `x.await.poll()` gives `poll`.
- The callee of a method call on a name chain is the chain text, with its parts joined by `.` and no white space. `self.x.y()` gives `self.x.y`. `s.parse::<u32>()` gives `s.parse`. A chain on several lines, `f.defs\n    .iter()`, gives `f.defs.iter`. Today that text keeps the line break and the indent (367 Rust USAGE edges in the same index).
- The `rust` row version goes from 3 to 4. The `rustai` row version goes from 2 to 3. The engine fingerprint changes, so the next delta extracts every file again, and the sync layer rejects a shared snapshot of the old engine.
- `PORTING.md` records the deviation under "Batch B4".
- `crates/gg-extract/tests/rust_method_chains.rs` pins the rows.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Rust method call callees".

## Impact

- `crates/gg-extract`: `src/lang/rust.rs` (the `callee_first` hook, the version), `src/lang/rustai.rs` (the version), `PORTING.md`, a new `tests/rust_method_chains.rs`, and three new `map` rows in `tests/rust_paths_and_impls.rs`.
- The engine fingerprint changes one time.
- Not in this change: the same problem in other rows. PHP, C#, Scala, and Python also record a receiver text with `(`. Perl does not. Each row needs its own hook and its own change.
- Not in this change: the Rust IMPORTS text keeps the `pub` and `pub(crate)` prefix. A parity pin holds that text.
