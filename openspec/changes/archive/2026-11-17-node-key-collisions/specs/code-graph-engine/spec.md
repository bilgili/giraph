## ADDED Requirements

### Requirement: Go method names
For a file of the `go` or `templ` row, the qualified name of a method SHALL be the qualified name of its receiver type, then `.`, then the method name. The receiver type name SHALL have no pointer star, no parentheses, and no type parameters. The receiver type segment SHALL come after the definition scope of the file. Two methods of one name on different receiver types SHALL be two nodes. A call inside a method SHALL give an edge from the node of that method.

#### Scenario: One method name on two types
- **WHEN** `util/util.go` defines `func (w *Widget) Bump() int` and `func (b *Box) Bump() int`
- **THEN** the delta has two Method nodes with the qualified names `util.Widget.Bump` and `util.Box.Bump`
- **AND** each node has the span of its own declaration

#### Scenario: Generic receiver
- **WHEN** a Go file defines `func (s *Stack[T]) Push(v T)`
- **THEN** the qualified name of the method ends with `Stack.Push`

#### Scenario: Call inside a method
- **WHEN** `util/util.go` defines `func (w *Widget) Grow() int { return w.Bump() }`
- **THEN** the delta has a `USAGE` edge with the callee text `w.Bump` from the Method node `util.Widget.Grow`
- **AND** the Module node of the file is not the source of that edge

### Requirement: TypeScript overload sets
For a file of the `typescript`, `tsx`, or `arkts` row, the overload signatures of one function name in one scope and the implementation of that name SHALL give one node. The scope SHALL be a module, a namespace, or an ambient block; an `export` and a `declare` keyword SHALL NOT split a set. The node SHALL have the signature of the implementation, or the signature of the first overload when the set has no implementation. The node SHALL start at the first line of the set and SHALL have the union of the spans. The body hash of the node SHALL cover the text of the whole set. The node SHALL have the type references of every member of the set. A call whose callee resolves to that name SHALL give a `CALLS` edge to that node.

#### Scenario: Overloaded function
- **WHEN** `util.ts` declares `export function over(a: number): number;`, `export function over(a: string): string;`, and `export function over(a: any): any { return a; }`
- **THEN** the delta has one Function node with the name `over`, and its span covers the three declarations

#### Scenario: Call of an overloaded function
- **WHEN** `main.ts` contains `import { over } from "./util"` and a function of `main.ts` calls `over(1)`
- **THEN** the graph has a `CALLS` edge from that function to the node of `over`

#### Scenario: Type references of the overloads
- **WHEN** `util.ts` declares `function load(p: Plan): Result;`, `function load(p: string): Result;`, and `function load(p: any): any { return p; }`
- **THEN** the node of `load` has `TYPE_REF` edges with the target names `Plan` and `Result`

#### Scenario: Edit of an overload signature
- **WHEN** a commit changes only the second overload signature of `over` in `util.ts`
- **THEN** the node of `over` differs between the two commits, and `commit_changes` lists `over` in `changed`

#### Scenario: Parenthesised receiver
- **WHEN** `util/util.go` defines `func (w (*Widget)) Same() {}` and `func (b (*Box)) Same() {}`
- **THEN** the delta has two Method nodes with the qualified names `util.Widget.Same` and `util.Box.Same`

#### Scenario: Ambient set
- **WHEN** `types.d.ts` declares `declare function dd(a: number): void;` and `declare function dd(a: string): void;`
- **THEN** the delta has one Function node with the name `dd`
