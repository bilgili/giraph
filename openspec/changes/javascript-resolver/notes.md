## Review probes p1 to p8 (task 5.8)

The review found wrong proofs in eight probe trees. The reviewed build is commit `c6e4203`. The fixed build is the debug build of the review round. Each command is `giraph index <tree>`, which reads only the committed tree. The table lists each wrong proof of the reviewed build and its result in the fixed build.

| Probe | Wrong proof of `c6e4203` | Fixed build | Finding |
|---|---|---|---|
| p1 | `a.g -> a.f`, `a.h -> b.k`, `a.i -> b.k`, `a.j -> b.k` | `USAGE` for each | W2 |
| p2 | `a.g -> a.f`, `a.h -> c.k`, `a.j -> c.k`, `a.n1`, `a.n2`, `a.n3 -> b.k` | `USAGE` for each | W2 |
| p3 | `main.go -> cond.a`, `-> infn.b`, `-> assign.c` | `USAGE` for each | W3 |
| p3 | `import { h }` of `mixed.js` gave `USAGE` | `CALLS main.go -> mixed.h` | W3 |
| p4 | `b.go -> typed.d.ts`, `IMPORTS b -> typed.d.ts` | `typed.js` for both | W4 |
| p5 | `main.go -> native.nat`, `main.go -> assign.pick` | `USAGE` for each | W3 |
| p5 | `shadow.go -> shadow.k` | `USAGE` | W1 |
| p6 | `wrap.log -> wrap.log` (`.js`, `.ts`), `wrap2.log -> wrap2.log`, `wrap2.other -> wrap2.log` | `USAGE` for each | W1 |
| p6 | `user.go -> wrap.ts:wrap.log` | `USAGE` | W1, the implicit export |
| p7 | `dts.go -> typed.d.ts` | `typed.js` | W4 |
| p7 | `wrap.ts:wrap.log -> wrap.log`; `usemixed.go` gave `USAGE` | `USAGE`; `CALLS usemixed.go -> mixed.h` | W1, W3 |
| p8 | `a.h -> a.f`, `b.h -> b.f` | `USAGE` for each | P1 |

Each `IMPORTS` edge of the reviewed build stays.

## Results that stay (limits)

These results of the fixed build are not proofs of the review list. The design records them as limits.

| Probe | Result | Reason |
|---|---|---|
| p3 | `main.go -> plain.d` | `plain.js` has no CommonJS write, so a top-level definition is an implicit export. |
| p3 | `main.go -> reader.e` | `reader.js` only reads `module.exports`. A read gives no mark. |
| p3 | `main.go -> rebind.f` | `exports = { f }` assigns the variable `exports`. The mark reads only a member of `exports`. |
| p4 | `b.go -> dir/index.ts` | A TypeScript index file comes before a JavaScript index file (D6 step 5). |
| p4 | `a.go -> one.js`, `-> two.mts` | A file of the stem comes before a directory index (S1). |
| p5 | `main.go -> m.c` | `let { c } = require(..); c = other;` assigns the binding again. The resolver does not read assignments. |
| p5 | `main.go -> express.Router` | `exports = module.exports = f` is no top-level `module.exports =` statement, so `exports.Router` stays an export. Node.js gives the same value. `express()` stays `USAGE`. |
| p8 | `a.g -> a.f`, `a.i -> a.f` (and `b.js`) | A local `const` or `let` in a function is no binding of the scope. Only parameters and nested `require` declarations are. |

## Other limits

- A local function with the name `require` does not stop the `require` bindings.
- `import * as ns from './cjs'; ns()` proves nothing.
- A `require` below the top level binds its names in its scope only to stop a proof. It proves no call.
