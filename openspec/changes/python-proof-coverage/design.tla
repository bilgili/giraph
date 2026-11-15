------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* Read set and dependent re-resolution of ONE file under resolution       *)
(* (a.py, or a.ts for the JavaScript case), for python-proof-coverage D5   *)
(* and D6 and javascript-resolver D4.                                       *)
(*                                                                          *)
(* Engine (crates/giraph/src/graph/affected.rs, build.rs): a commit changes *)
(* a set of paths; the file is re-resolved only when a changed path is one *)
(* of its recorded dependency rows (the dep rule).  Otherwise the stored   *)
(* target and the stored rows stay.  A full index resolves from scratch.   *)
(*                                                                          *)
(* The resolver is abstracted to: target and read set as a function of the *)
(* tree.  TLC checks that the target depends only on the paths in the read *)
(* set (FoldEqualsFull), that a proof is never wrong (ProvenIsTrue), that  *)
(* no correct 1.0.1 proof is lost (KeepsV101Proofs), and that no call site *)
(* probes a path that no import statement names along the binding chain    *)
(* (NoCallSiteProbe).                                                       *)
(*                                                                          *)
(* Mode:                                                                    *)
(*   "v101"      giraph 1.0.1 (call-site submodule step, no scoped imports) *)
(*   "asWritten" the designs as written, every probe recorded by the view  *)
(*   "specRows"  as written, but the rows are the literal D6 sentence:     *)
(*               the candidate paths of the file's OWN import statements   *)
(*   "fixed"     the designs with the review fixes                         *)
(*                                                                          *)
(* Cases (source of the file under resolution):                            *)
(*   fromB        from b import f ; f()                                     *)
(*   fnB          from impl import f ; def run(): from b import f ; f()    *)
(*   fnAssign     def run(c): from b import f ; if c: f = len ; f()        *)
(*   nestedShadow def outer(): def f() ; def g(): from b import f ; f()    *)
(*   pkgOnly      import pkg ; pkg.sub.g()                                  *)
(*   pkgSub       import pkg.sub ; pkg.sub.g()                              *)
(*   jsExt        (a.ts) import { helper } from "./util.js" ; helper()      *)
(* Paths outside the universe (b/__init__.py, pkg.py, ...) are absent at    *)
(* every commit, so they can never trigger the dep rule; they are omitted. *)
(***************************************************************************)
EXTENDS Sequences, FiniteSets

CONSTANT Mode

ASSUME Mode \in {"v101", "asWritten", "specRows", "fixed"}

Paths == {"b.py", "impl.py", "pkg/__init__.py", "pkg/sub.py", "util.ts", "util.js"}

\* Content of a path at a commit; "none" is an absent path.
\*   b.py:            defF = def f ; reexF = from impl import f
\*   impl.py:         defF = def f ; empty = no f
\*   pkg/__init__.py: empty ; relSub = from .sub import g (binds pkg.sub as a side effect)
\*   pkg/sub.py:      defG = def g ; empty = no g
\*   util.ts/util.js: defH = export function helper
Dom(p) ==
  CASE p = "b.py"            -> {"none", "defF", "reexF"}
    [] p = "impl.py"         -> {"none", "defF", "empty"}
    [] p = "pkg/__init__.py" -> {"none", "empty", "relSub"}
    [] p = "pkg/sub.py"      -> {"none", "defG", "empty"}
    [] OTHER                 -> {"none", "defH"}

AllContent == UNION {Dom(p) : p \in Paths}

Trees == {t \in [Paths -> AllContent] : \A p \in Paths : t[p] \in Dom(p)}

Cases == {"fromB", "fnB", "fnAssign", "nestedShadow", "pkgOnly", "pkgSub", "jsExt"}

R(t, r) == [t |-> t, r |-> r]

\* `from b import f` followed through the view (py_resolve lookup / attr).
FromB(tr) ==
  CASE tr["b.py"] = "defF"  -> R("b.f", {"b.py"})
    [] tr["b.py"] = "reexF" -> R(IF tr["impl.py"] = "defF" THEN "impl.f" ELSE "none",
                                 {"b.py", "impl.py"})
    [] OTHER                -> R("none", {"b.py"})

\* `from impl import f` at module scope.
FromImpl(tr) == R(IF tr["impl.py"] = "defF" THEN "impl.f" ELSE "none", {"impl.py"})

SubG(tr) == IF tr["pkg/sub.py"] = "defG" THEN "pkg.sub.g" ELSE "none"

\* First indexable candidate wins; the probes are the prefix up to it.
RECURSIVE First(_, _)
First(tr, seq) ==
  IF seq = <<>> THEN R("none", {})
  ELSE IF tr[Head(seq)] # "none" THEN R(Head(seq), {Head(seq)})
  ELSE LET rest == First(tr, Tail(seq)) IN R(rest.t, rest.r \cup {Head(seq)})

\* Candidate order of "./util.js" from a .ts file.
\*   v101:      stem + TS extensions only        -> util.ts
\*   asWritten: D4 step 1 "p itself" first       -> util.js, util.ts, ...
\*   fixed:     TS extensions before JS ones     -> util.ts, util.js
JsCands(m) ==
  CASE m = "v101"                     -> <<"util.ts">>
    [] m \in {"asWritten", "specRows"} -> <<"util.js", "util.ts">>
    [] OTHER                          -> <<"util.ts", "util.js">>

\* Target of the call and every path the resolver probes for the file
\* (call sites and the IMPORTS edges of every import statement).
Res(m, c, tr) ==
  CASE c = "fromB" -> FromB(tr)
    [] c = "fnB" ->
         IF m = "v101"
         THEN FromImpl(tr)                      \* scoped import invisible: wrong module binding
         ELSE LET x == FromB(tr) IN R(x.t, x.r \cup {"impl.py"})
    [] c = "fnAssign" ->
         CASE m = "v101"  -> R("none", {})       \* import invisible, no module binding
           [] m = "fixed" -> R("none", {"b.py"}) \* f is also assigned in run: Bound(None)
           [] OTHER       -> FromB(tr)           \* D5 reads only the import facts
    [] c = "nestedShadow" ->
         CASE m = "v101"  -> R("a.outer.f", {})
           [] m = "fixed" -> FromB(tr)           \* one innermost-first walk over defs and imports
           [] OTHER       -> R("a.outer.f", {"b.py"}) \* D5: lexical before local
    [] c = "pkgOnly" ->
         CASE m = "v101"  -> R(SubG(tr), {"pkg/__init__.py", "pkg/sub.py"})
           [] m = "fixed" ->
                IF tr["pkg/__init__.py"] = "relSub"   \* __init__ imports .sub: pkg.sub is bound
                THEN R(SubG(tr), {"pkg/__init__.py", "pkg/sub.py"})
                ELSE R("none", {"pkg/__init__.py"})
           [] OTHER       -> R("none", {"pkg/__init__.py"}) \* D6: a.py names no pkg.sub
    [] c = "pkgSub" -> R(SubG(tr), {"pkg/__init__.py", "pkg/sub.py"})
    [] c = "jsExt"  -> First(tr, JsCands(m))

\* What the program does at run time (Python import system; tsc with allowJs).
\* "amb": more than one binding reaches the call, so no single target exists.
Truth(c, tr) ==
  CASE c \in {"fromB", "fnB", "nestedShadow"} -> FromB(tr).t
    [] c = "fnAssign" -> "amb"
    [] c = "pkgOnly"  -> IF tr["pkg/__init__.py"] = "relSub" THEN SubG(tr) ELSE "none"
    [] c = "pkgSub"   -> SubG(tr)
    [] c = "jsExt"    -> First(tr, <<"util.ts", "util.js">>).t

\* Candidate paths of the import statements of the file.
OwnImportCands(c) ==
  CASE c \in {"fromB", "fnAssign", "nestedShadow"} -> {"b.py"}
    [] c = "fnB"     -> {"b.py", "impl.py"}
    [] c = "pkgOnly" -> {"pkg/__init__.py"}
    [] c = "pkgSub"  -> {"pkg/__init__.py", "pkg/sub.py"}
    [] c = "jsExt"   -> {"util.ts", "util.js"}

\* ... plus the candidates of the import statements of every file that the
\* binding chain reaches (b.py's re-export, pkg/__init__.py's `from .sub`).
ImportClosure(c, tr) ==
  OwnImportCands(c)
    \cup (IF c \in {"fromB", "fnB", "fnAssign", "nestedShadow"} /\ tr["b.py"] = "reexF"
          THEN {"impl.py"} ELSE {})
    \cup (IF c = "pkgOnly" /\ tr["pkg/__init__.py"] = "relSub"
          THEN {"pkg/sub.py"} ELSE {})

\* Dependency rows that the engine stores for the file.
Deps(m, c, tr) == IF m = "specRows" THEN OwnImportCands(c) ELSE Res(m, c, tr).r

\* The partition of the file that a full index of `tr` gives.
Full(c, tr) == [t |-> Res(Mode, c, tr).t, deps |-> Deps(Mode, c, tr)]

VARIABLES tree, case, stored
vars == <<tree, case, stored>>

Init ==
  /\ tree \in Trees
  /\ case \in Cases
  /\ stored = Full(case, tree)

\* One commit: any set of paths changes.  The file under resolution does not
\* change (it is always in its own changed set, so a change of it is trivial).
Commit ==
  \E t2 \in Trees :
    /\ t2 # tree
    /\ LET changed == {p \in Paths : tree[p] # t2[p]}
       IN stored' = IF changed \cap stored.deps # {} THEN Full(case, t2) ELSE stored
    /\ tree' = t2
    /\ UNCHANGED case

Spec == Init /\ [][Commit]_vars

TypeOK ==
  /\ tree \in Trees
  /\ case \in Cases
  /\ stored.deps \subseteq Paths

\* Fold equals full index: stored target AND stored rows.
FoldEqualsFull == stored = Full(case, tree)

\* D6 contract of the engine: a proven target is the run-time target.
ProvenIsTrue ==
  LET t == Full(case, tree).t IN t = "none" \/ t = Truth(case, tree)

\* No correct proof of giraph 1.0.1 disappears.
KeepsV101Proofs ==
  LET v == Res("v101", case, tree).t
      w == Truth(case, tree)
  IN (v = w /\ w \notin {"none", "amb"}) => Full(case, tree).t = w

\* D6 intent: no row comes from a call-site segment that no import names.
NoCallSiteProbe == Deps(Mode, case, tree) \subseteq ImportClosure(case, tree)
=============================================================================
