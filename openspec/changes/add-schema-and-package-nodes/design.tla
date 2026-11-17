------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-schema-and-package-nodes: the package index and the package rule    *)
(* (design D5) over a commit history and the watcher.                      *)
(*                                                                         *)
(* The partition of a manifest holds its Package node and one DEPENDS_ON   *)
(* edge per dependency. The target of an edge comes from a tree-wide      *)
(* package index, so the partition of one manifest depends on every other  *)
(* manifest of the domain. The builder records no Dep for this lookup. The *)
(* package rule instead rebuilds every manifest of the domain when any     *)
(* changed path is a manifest. This model checks that the rule keeps       *)
(* "fold equals full index" for commits, checkouts, and the working delta. *)
(*                                                                         *)
(* Abstraction:                                                            *)
(* - One ecosystem. A manifest state is Out (not in the tree domain:       *)
(*   absent, or excluded by add-index-exclude-file), NoName (in the domain *)
(*   without a package name), or a package name.                           *)
(* - A change of the state of a manifest is a changed path. For Out <-> in *)
(*   by an exclude edit, add-index-exclude-file D4 (widen) gives this; its *)
(*   own design.tla checks that step.                                       *)
(* - The dependencies of each manifest are fixed (a dependency edit is a   *)
(*   byte change of that manifest only, and the rule rebuilds it).          *)
(* - The fingerprint path (Affected::All) is the archived                  *)
(*   signature-type-edges model and is left out.                            *)
(*                                                                         *)
(* Variants (run from a scratch copy; not kept here):                      *)
(*   PackageRule = FALSE        -> FoldEqualsIndex fails: a new manifest   *)
(*                                 named "core" leaves the name edge of a  *)
(*                                 dependent in the fold.                   *)
(*   INVARIANT DesignEqualsSpec -> fails: the spec delta says "exactly one *)
(*                                 other Package node", D5 says "exactly   *)
(*                                 one key, and not this file". A manifest *)
(*                                 named "core" that depends on "core",    *)
(*                                 beside a second "core", differs.        *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS Man,         \* manifest paths
          PackageRule  \* TRUE: D5 package rule in graph::affected

ASSUME PackageRule \in BOOLEAN

Names == {"core", "other"}
States == Names \cup {"NoName", "Out"}
Trees == [Man -> States]

\* Dependency names of each manifest (as written, one per package_key).
Deps(m) == CASE m = 1 -> {"core", "other"}
             [] m = 2 -> {"core"}
             [] OTHER -> {}

InDomain(t) == {m \in Man : t[m] # "Out"}

\* D5: exactly one key for the name, and that key is not this file.
TgtDesign(t, m, d) ==
  LET C == {k \in Man : t[k] = d}
  IN IF \E k \in C : C = {k} /\ k # m
       THEN <<"node", CHOOSE k \in C : TRUE>>
       ELSE <<"name", 0>>

\* Spec delta wording: exactly one OTHER Package node with the name.
TgtSpec(t, m, d) ==
  LET O == {k \in Man \ {m} : t[k] = d}
  IN IF Cardinality(O) = 1
       THEN <<"node", CHOOSE k \in O : TRUE>>
       ELSE <<"name", 0>>

NoPkg == [pkg |-> "none", deps |-> {}]

\* The partition of manifest m in a full index of t.
PartBy(t, m, spec) ==
  IF t[m] \in Names
    THEN [pkg |-> t[m],
          deps |-> {<<d, IF spec THEN TgtSpec(t, m, d) ELSE TgtDesign(t, m, d)>> : d \in Deps(m)}]
    ELSE NoPkg

Full(t) == [m \in Man |-> PartBy(t, m, FALSE)]
FullSpec(t) == [m \in Man |-> PartBy(t, m, TRUE)]

Changed(t1, t2) == {m \in Man : t1[m] # t2[m]}

\* affected(): the changed paths, plus every manifest of the new domain when
\* a changed path is a manifest (the package rule).
Keys(t1, t2) ==
  LET ch == Changed(t1, t2)
  IN ch \cup (IF PackageRule /\ ch # {} THEN InDomain(t2) ELSE {})

\* incremental(): rebuild the partitions of Keys at t2, keep the others.
Inc(f, t1, t2) == [m \in Man |-> IF m \in Keys(t1, t2) THEN Full(t2)[m] ELSE f[m]]

VARIABLES tree,  \* the tree of the source HEAD commit
          fold,  \* the fold of the graph commits along HEAD
          work   \* the working tree

vars == <<tree, fold, work>>

Init == /\ tree \in Trees
        /\ fold = Full(tree)
        /\ work = tree

\* The user edits the working tree.
Edit == /\ work' \in Trees \ {work}
        /\ UNCHANGED <<tree, fold>>

\* A commit of the working tree, then the hook runs sync.
Commit == /\ work # tree
          /\ tree' = work
          /\ fold' = Inc(fold, tree, work)
          /\ UNCHANGED work

\* A checkout or a fetch moves HEAD to any tree; sync folds its delta.
Checkout == \E t2 \in Trees \ {tree} :
              /\ tree' = t2
              /\ fold' = Inc(fold, tree, t2)
              /\ work' = t2

Next == Edit \/ Commit \/ Checkout

Spec == Init /\ [][Next]_vars

TypeOK == /\ tree \in Trees
          /\ work \in Trees

\* The fold at HEAD equals a full index of HEAD.
FoldEqualsIndex == fold = Full(tree)

\* The watcher: the fold of the HEAD tag plus WORKING.jsonl equals a full
\* index of the working tree (watch::cycle runs incremental against it).
WorkingEqualsIndex == Inc(fold, tree, work) = Full(work)

\* A node target always names a Package of the domain with that name, and
\* never the depending package itself.
TargetsSound ==
  \A m \in Man : \A e \in fold[m].deps :
    e[2][1] = "node" => /\ e[2][2] # m
                       /\ tree[e[2][2]] = e[1]

\* The design target rule equals the spec delta wording (scratch variant).
DesignEqualsSpec == Full(tree) = FullSpec(tree)
=============================================================================
