## Why

giraph records a use of a name only when the name is a callee or a call argument (design D4 of `add-giraph-v1`: "function passed as a value"). A plain read has no edge. So the graph cannot answer "which functions read this constant".

In the benchmark on the Python repository `skinny`, `MAX_FRAMES_IN_FLIGHT` is read in four methods of `renderer.py`. The graph finds two of them, the two that pass the name as a call argument. It misses the read in a comparison (`self._pick_frame_count < MAX_FRAMES_IN_FLIGHT + 1`) and the read as an operand (`(f + 1) % MAX_FRAMES_IN_FLIGHT`).

This change has the lowest priority of the changes that came from the benchmark. `git grep -w` answers the same question for about the same number of tokens (376 against 419). The gain is in `impact`: a change of a constant then reaches the functions that read it, and their callers.

## What Changes

- A new edge kind `READS`: a function, a method, or a class reads a module-level variable. The edge has a node target. No `READS` edge targets a name.
- For a Python file, a read of a name inside a function, a method, or a class body gives one `READS` edge when the resolver proves that the name is exactly one `Variable` node of a module scope. A read as a call argument counts. A name that the function binds gives no edge.
- The Python resolver proves the variable of a module-level assignment. Today it proves no variable.
- `impact` and `file_graph` accept `READS` in `kinds` and `edge_kinds`. The default kinds of `impact` do not change.
- The plugin version of `python` and the version of the Python resolver go up by one.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Proven variable reads".
- `graph-query-server`: a new requirement "Reads in impact and file graph".

## Impact

- `crates/gg-extract`: `src/facts.rs` (the read fact), `src/lang/python.rs` (the read sites), `src/resolve.rs` (the read rule in `run`, a new vector in `Resolution`), `src/py_resolve.rs` (the assignment rule), new fixture tests.
- `crates/giraph`: `src/graph/model.rs` (the edge kind), `src/graph/build.rs` (the edge), `src/query/mod.rs` (the strength), both index stores (the kind value), `tests/index.rs`, `tests/query.rs`.
- This change lands after `python-proof-coverage`. It uses the scope bindings and the probe rule of that change.
- `README.md` and `docs/mcp-server.md` (the edge table and the tool text).
- The delta format gets a tenth edge kind. The engine fingerprint changes once.
- Not in this change: TypeScript and JavaScript. Their block scopes need a different rule for local names.
