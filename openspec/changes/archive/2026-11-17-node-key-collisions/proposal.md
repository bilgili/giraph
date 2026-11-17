## Why

The requirement "Node key uniqueness" merges two definitions of one file that have the same kind, qualified name (QN), and signature. A probe of nine languages with giraph 1.0.1 found two rows where that rule gives a wrong set of nodes:

1. **Go methods of different types merge.** The QN of a Go method has no receiver type. `func (w *Widget) Bump() int` and `func (b *Box) Bump() int` in `util.go` become one node `go.util.Bump` with the span 13 to 19. Each `String()`, `Error()`, or `Close()` of one file merges in the same way. `callers` of one method then answers for both.
2. **A TypeScript function overload set is three nodes.** `function over(a: number): number;`, `function over(a: string): string;`, and the implementation give three nodes with the QN `ts.util.over`. The resolver proves a call only when its target is one node key, so a call of an overloaded function through a proven import stays a `USAGE` edge. The same holds in a namespace, for an ambient declaration, and in a `.d.ts` file.

## What Changes

- The QN of a Go method holds its receiver type: `<scope>.<Type>.<name>`. This is the form that a Rust `impl` method has today. The definition and the calls inside the method use the same QN.
- In one TypeScript scope, the overload signatures of one function name and the implementation of that name give one node. The node has the signature of the implementation, the first line of the set, and the type references of every member. With no implementation, it has the signature of the first overload.
- The row versions of `go`, `templ`, `typescript`, `tsx`, and `arkts` go up.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: two new requirements: "Go method names" and "TypeScript overload sets".

## Impact

- `crates/gg-extract`: `src/lang/b4_common.rs` (one helper for the QN of a Go method), `src/lang/go.rs` and the `templ` row (the `func_qn` hook, the versions), `src/lang/typescript.rs` (the overload rule in the shared hooks, the version), `src/lang/tsx.rs` and `src/lang/arkts.rs` (the versions), `PORTING.md`, new fixture tests.
- `crates/giraph`: no code change.
- The id of each Go method changes, because the QN is part of the node key. The engine fingerprint changes once.
- Not in this change:
  - Slang overloads with an empty signature. The change `slang-first-class` gives Slang its signatures.
  - Overloads of a class method, an abstract method, and an interface member in TypeScript. The probe shows no collision there: a class method with overloads is one node today, and an interface member is no node.
  - A header and a source file that share a module QN (`util.h` and `util.cpp`). Their nodes have different files, so they do not merge.
  - Two Rust trait implementations that give one type the same method (`fmt` of `Display` and of `Debug`), and two C# types of one name in two namespaces of one file. Both merge today. Each needs a decision on the form of the QN, in a change of its own.
