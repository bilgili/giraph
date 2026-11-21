//! `javascript-resolver` D8, D9 and the re-review: over random commit
//! sequences of JS-family files the fold of the incremental deltas equals
//! the full index. The bodies hit the declaration rule (an own definition,
//! an object-literal method, an import beside a nested definition), the
//! block bindings (a namespace, an IIFE, a `catch`, an anonymous class
//! body), `export *`, and JSX.

use super::*;

const PATHS: &[&str] = &["c.js", "d.js", "e.ts", "f.ts", "g/index.ts", "h.tsx"];
const BODIES: &[&str] = &[
    "import { h } from './d';\nfunction f() { function h() {} h(); }\nfunction g() { h(); }\nexport function k() { const h = () => 1; h(); }\n",
    "export function h() {}\nexport function k() {}\n",
    "export const o = { h() {} };\nfunction h(a) {}\nexport * from './c';\n",
    "(function () { function h() {} function w() { h(); } w(); })();\nconst o = { h() {} };\nexport { o };\n",
    "import { h, k, N } from './f';\nnamespace M { function z() {} export function y() { z(); h(); } }\nfunction q() { const h = () => 1; h(); k(); N.h(); }\n",
    "export namespace N { export function h() {} }\nexport function h() {}\nexport * from './d';\n",
    "import * as d from './d';\nimport { k } from './e';\nexport function r() { { const k = () => 2; k(); } k(); d.h(); }\n",
    "import { H } from './h';\nexport function App() { const Inner = () => <H />; return <Inner />; }\n",
    "export function H() { return null; }\nexport const O = { H() {} };\n",
    "import { k } from './g';\nfunction s() { try { k(); } catch (k) { k(); } }\n",
    "export * from './f';\nexport function k() { function N() {} N(); }\n",
    "const X = class { m() { function h() {} h(); } }; const o = { h() {} }; export { o, X };\n",
    "",
];

proptest! {
    #![proptest_config(ProptestConfig { cases: 1000, ..ProptestConfig::default() })]

    #[test]
    fn js_fold_equals_index(init in prop::collection::vec(op_in(PATHS.len(), BODIES.len()), 0..10), commits in prop::collection::vec(prop::collection::vec(op_in(PATHS.len(), BODIES.len()), 1..4), 1..10)) {
        let mut tree = BTreeMap::new();
        step_in(&mut tree, &init, PATHS, BODIES);
        let root = root_delta(&MemTree(tree.clone()), &sha(0)).unwrap();
        let mut f = fold([&decode(&encode(&root)).unwrap()]).unwrap();
        for (i, ops) in commits.iter().enumerate() {
            let old = tree.clone();
            let renames = step_in(&mut tree, ops, PATHS, BODIES);
            advance(&mut f, i + 1, &old, &tree, renames);
        }
    }
}
