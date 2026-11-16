## Context

`usages.rs` keeps the call-reference candidates of upstream and drops plain value reads. The reason was size: a name-targeted edge for each read of each name is most of the tokens of a file.

The Python resolver cannot prove a module-level variable today. `ns_statement` records an assignment `LIMIT = 2` as a `Shadow` fact with the reason `Value`, and `py_resolve::lookup` maps each `Shadow` fact to "bound, not proven". `resolve::run` proves calls, imports, and bases, and keeps a call target only when its kind is callable.

The change `python-proof-coverage` adds `py_scope_bindings` (the names that each function scope and each class scope binds) and one walk over the enclosing scopes in `value`. It also limits the probes of a call site.

The edge kinds are `DEFINES`, `CONTAINS`, `IMPORTS`, `CALLS`, `USAGE`, `INHERITS`, `IMPLEMENTS`, `TYPE_REF`, and `RENAMED_FROM`. `query::Strength::of` gives each kind its strength. The tool schemas take their kind lists from `EdgeKind::ALL`.

## Goals / Non-Goals

**Goals:**
- `impact` of a module-level constant reaches the functions that read it.
- The graph grows only by proven edges, one for each pair of a reader and a variable.

**Non-Goals:**
- Reads of local variables, of parameters, of attributes of an object (`self.x`), and of class attributes.
- An edge for a read that the resolver does not prove.
- Writes. An assignment to a module-level name inside a function (`global x`) gives no edge.
- TypeScript and JavaScript.

## Decisions

### D1. A new edge kind `READS`

A proven read is not a `CALLS` edge, and a `USAGE` edge is unproven by definition. `READS` gets its own kind. Its source is a `Function`, `Method`, or `Class` node. Its target is a `Variable` node. The builder writes at most one `READS` edge for one pair of source and target. `Strength::of` gives `READS` the strength `proven`.

Discarded: a `USAGE` edge with a node target. Each tool gives `USAGE` the strength `unproven`, and the stores key `USAGE` by the name.

### D2. A module-level assignment proves its variable

`py_resolve::lookup` resolves a last binding fact `Shadow` with the reason `Value`, whose statement assigns one identifier, to `def_val` of the name. That value is the `Variable` node of the assignment. A call does not change: `run` keeps a call target only when its kind is a function, a method, or a class. This rule has the same owner as the class rule of `python-proof-coverage`.

### D3. Read sites of Python

The Python hooks record a read fact `(name, scope_qn)` for:

- an `identifier` in an expression position, a call argument included;
- an `attribute` chain of identifiers, with its full dotted text (`config.LIMIT`), a call argument included.

The read fact has two QNs. `reader_qn` is the node that reads: the nearest function or class that encloses the read, and the source of the edge. `scope_qn` is the scope where Python evaluates the read. They differ for the header of a definition. A parameter default, a decorator, and a class base or keyword run in the scope that encloses the `def` or the `class`. For such a read, `scope_qn` is the enclosing frame, with the class-first rule when that frame is a class body. So `def f(n=LIMIT): from c import LIMIT` reads the module `LIMIT`, and `class K: LIMIT = 5; def m(self, n=LIMIT)` reads the class attribute and gives no edge. The resolver owns this rule through the scope of the fact; the extractor does not test bindings for it. The site context of `python-proof-coverage` D3 gives `reader_qn`, `scope_qn`, `scope_line`, and `class_first`. A call fact gets the same scope fields from the same context.

A class scope is visible only to code directly in the class body. A lambda body, or a comprehension except its first iterable, between the read and the class body sets `class_first` to false. A lambda default runs in the context around the lambda, so `class C: X = 1; f = lambda a=X: a` reads the class attribute and gives no edge. A class binding counts only when it takes effect on a line before the read (`python-proof-coverage` D3, statement order). It also counts only when no `if`, loop, `match`, or `with` holds it. So `class C: from m import V; f = lambda: V` reads the module `V`. The first iterable of a comprehension runs in the context around the comprehension, so a target of the comprehension does not hide it.

A lambda inside a comprehension sees the variables of the comprehension: the lambda context keeps the visible targets. A lambda parameter is a parameter binding already. One rule tests the head of a read. A parameter of an open `def` or lambda binds it, unless the `def` header holds the read. A visible comprehension target binds it too. The call hook uses the same comprehension test, so `[lambda: f() for f in fs]` no longer proves a module-level `f`.

When two definitions of one file have one QN (a property getter and setter, `@overload` variants), the builder gives a read the node of the definition that holds it, through the first line of that definition, not the first node of the QN. The hooks record no fact for a callee, a keyword-argument name, an attribute member alone, or a definition name. They record none for an assignment target, an import name, a `del` target, or a name in an annotation. A name is a `del` target when its chain of tuples, lists, parentheses, and expression lists ends at a `delete_statement`. The site context carries this mark. So `del (A, B)` and `del [A, B]` give no fact, `del X.y` gives no fact, and `del Z[0]` reads `Z`. A read at module level, outside every function and class, gives no fact. The hooks record one fact for one pair of name and scope.

A call argument still gives its `Usage` fact too. So `f(LIMIT)` gives a `USAGE` edge by name, as today, and a `READS` edge when the resolver proves `LIMIT`.

### D4. The proof

`Resolution` gets `reads`, parallel to the read facts. `run` resolves each read with `value` from its scope and keeps a result only when its kind is `Variable`. A call goes through the same `value` from its own scope fields. `value` walks the scopes of `python-proof-coverage`: a class scope first when `class_first` is true, then the enclosing function scopes, then the module scope. A scope that binds the head with a parameter or an assignment stops the walk with no proof. A scope that binds it with an import gives the target of the import. The probe rule of that change applies: a read adds no probe for a path that no import statement names.

### D5. Tools

`EdgeKind::ALL` gets `READS`, so the `kinds` enumeration of `impact` and the `edge_kinds` enumeration of `file_graph` hold it with no other edit. An absent `kinds` keeps its meaning (`CALLS`, `INHERITS`, `IMPLEMENTS`, `IMPORTS`), so no answer of today changes. `kinds: []` means every kind and so includes `READS`.

`docs/mcp-server.md` gives the recipe: the readers of a constant are `impact` with `kinds: ["READS"]` and `depth: 1`.

An older binary rebuilds its own index store, because it finds the schema-2 tables. An older binary cannot fold or advance a graph repository that holds a `READS` delta: it fails with the error `unknown edge kind READS`.

### D6. Order, versions, and tests

This change lands after `python-proof-coverage`. It needs the scope bindings and the probe rule of that change.

The plugin version of `python` and the version of the Python resolver each go to one above their value at the time of the merge.

- `crates/gg-extract/tests/python_reads.rs`: a read in a comparison, as an operand, as a call argument, as a default argument, through a module-level import, through a function-scope import, and through `module.NAME`; a local of the same name; a parameter of the same name; a `global` statement; a read in a nested function; a read in a class body; a class attribute of the same name.
- `crates/giraph/tests/index.rs`: one `READS` edge for two reads of one name in one function.
- `crates/giraph/tests/query.rs`: `impact` with `kinds: ["READS"]`, and the default `impact` with no `READS` edge.

## No TLA+ model

No TLA+ model: this change adds a fact and a proof rule to pure per-file functions and an edge kind to read-only queries. A read goes through the same `value` and the same view as a call, so the model of `python-proof-coverage` covers its probes. The design review confirmed this.

## Risks / Trade-offs

- [The graph grows] → One edge for each pair of a function and a module-level variable that it reads. Task 4.2 measures the growth on `skinny` before the merge.
- [A tenth edge kind is a format change] → The engine fingerprint changes, and the sync layer already rejects a snapshot of another engine.
- [A module-level name with two assignments] → The last binding wins, as for every namespace fact. `def_val` gives one node for one QN.
- [The priority is low] → The change can wait until the other changes show their effect on the benchmark.
