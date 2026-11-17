------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-index-exclude-file: the domain widen step (design D4) over a commit *)
(* history and the watcher.                                                *)
(*                                                                         *)
(* An edit of .giraphignore changes the tree domain at paths that the      *)
(* commit does not touch. D4 gates on ".giraphignore in changes.changed",  *)
(* and then adds the symmetric difference of the File nodes of the base    *)
(* fold and the new domain to changed and added_deleted. The existing      *)
(* dep rule and folder rule of graph::affected do the rest. This model     *)
(* checks that the incremental delta equals a full index for every pair of *)
(* trees (commit, checkout, fetch, and the working delta of the watcher).  *)
(*                                                                         *)
(* Abstraction:                                                            *)
(* - Files a, b, c. File a is at the root and imports the module of file   *)
(*   b, so its resolver probes the path b. Files b and c are in folder D.  *)
(* - Patterns: "D/" (excludes D, so b and c by the git parent rule) and    *)
(*   "b". The parent rule itself is a pure function (D1).                  *)
(* - A partition: node (File node present), imp (the IMPORTS target of a:  *)
(*   "node" when b is in the domain, else "name"), kids (CONTAINS children *)
(*   of the Folder node D).                                                *)
(* - The base deps of a hold the probe of b whenever a was built: Probe    *)
(*   records a miss too (build.rs Probe::facts inserts before the lookup). *)
(* - The fingerprint path (Affected::All) is the archived                  *)
(*   signature-type-edges model and is left out.                            *)
(*                                                                         *)
(* Variants (run from a scratch copy; not kept here):                      *)
(*   Gate = FALSE              -> fails: an exclude edit leaves the nodes  *)
(*                                of b and c in the fold.                   *)
(*   WidenAddedDeleted = FALSE -> fails: the Folder node D survives when   *)
(*                                its last file leaves the domain.          *)
(*   ProbeMisses = FALSE       -> fails: re-including b leaves the IMPORTS *)
(*                                edge of a as a name edge (the dep rule    *)
(*                                needs the negative dep).                  *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS Gate,              \* TRUE: D4 widen when .giraphignore changed
          WidenAddedDeleted, \* TRUE: widen also adds to added_deleted
          ProbeMisses        \* TRUE: a probe of an absent path is a Dep

ASSUME Gate \in BOOLEAN /\ WidenAddedDeleted \in BOOLEAN /\ ProbeMisses \in BOOLEAN

Files == {"a", "b", "c"}
InD == {"b", "c"}
Pats == {"D/", "b"}
Keys == Files \cup {"D/"}
Trees == [pres : SUBSET Files, ign : SUBSET Pats]

Excluded(f, ign) == CASE f = "b" -> ("b" \in ign \/ "D/" \in ign)
                      [] f = "c" -> "D/" \in ign
                      [] OTHER   -> FALSE

\* graph::domain::files
Dom(t) == {f \in t.pres : ~Excluded(f, t.ign)}

Part(t, k) ==
  CASE k = "a" ->
         [node |-> "a" \in Dom(t),
          imp  |-> IF "a" \notin Dom(t) THEN "none"
                   ELSE IF "b" \in Dom(t) THEN "node" ELSE "name",
          kids |-> {}]
    [] k \in InD ->
         [node |-> k \in Dom(t), imp |-> "none", kids |-> {}]
    [] k = "D/" ->
         [node |-> Dom(t) \cap InD # {}, imp |-> "none", kids |-> Dom(t) \cap InD]

Full(t) == [k \in Keys |-> Part(t, k)]

FileNodes(f) == {x \in Files : f[x].node}

\* The base deps of a: the probe of b (D7 dep rule input).
DepAB(f) == f["a"].node /\ (ProbeMisses \/ f["a"].imp = "node")

\* graph::affected::incremental with domain::widen (D4).
Inc(f, t1, t2) ==
  LET moved == {x \in Files : (x \in t1.pres) # (x \in t2.pres)}
      gate  == Gate /\ t1.ign # t2.ign
      w     == IF gate THEN (FileNodes(f) \ Dom(t2)) \cup (Dom(t2) \ FileNodes(f)) ELSE {}
      ch    == moved \cup w
      ad    == moved \cup (IF WidenAddedDeleted THEN w ELSE {})
      keys  == ch
               \cup (IF "b" \in ch /\ DepAB(f) THEN {"a"} ELSE {})
               \cup (IF ad \cap InD # {} THEN {"D/"} ELSE {})
  IN [k \in Keys |-> IF k \in keys THEN Part(t2, k) ELSE f[k]]

VARIABLES tree,  \* the tree of the source HEAD commit (its .giraphignore included)
          fold,  \* the fold of the graph commits along HEAD
          work   \* the working tree (the Overlay of the watcher)

vars == <<tree, fold, work>>

Init == /\ tree \in Trees
        /\ fold = Full(tree)
        /\ work = tree

Edit == /\ work' \in Trees \ {work}
        /\ UNCHANGED <<tree, fold>>

Commit == /\ work # tree
          /\ tree' = work
          /\ fold' = Inc(fold, tree, work)
          /\ UNCHANGED work

Checkout == \E t2 \in Trees \ {tree} :
              /\ tree' = t2
              /\ fold' = Inc(fold, tree, t2)
              /\ work' = t2

Next == Edit \/ Commit \/ Checkout

Spec == Init /\ [][Next]_vars

TypeOK == tree \in Trees /\ work \in Trees

\* The fold at HEAD equals a full index of HEAD.
FoldEqualsIndex == fold = Full(tree)

\* watch::cycle: the fold of the HEAD tag plus WORKING.jsonl equals a full
\* index of the working tree.
WorkingEqualsIndex == Inc(fold, tree, work) = Full(work)

\* A reverted edit gives the empty delta, so the cycle deletes WORKING.jsonl.
RevertIsEmpty == work = tree => Inc(fold, tree, work) = fold

\* A Folder node exists only for an ancestor of an indexed file.
NoEmptyFolder == fold["D/"].node <=> (Dom(tree) \cap InD # {})

\* The lemma behind all of the above: from a full index of any t1, the
\* incremental delta to any t2 is a full index of t2.
IncrementalIsFull == \A t1, t2 \in Trees : Inc(Full(t1), t1, t2) = Full(t2)
=============================================================================
