------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* signature-type-edges: the upgrade transition of a graph repository.     *)
(*                                                                         *)
(* The change itself is pure per-file code. This model checks the claim    *)
(* of D6 that it rests on: after the upgrade, the existing fold, sync, and *)
(* fingerprint rules give a fold that equals a full index, and an old      *)
(* binary never folds a partial graph.                                     *)
(*                                                                         *)
(* - A graph repository holds one create-only tag per tagged source commit *)
(*   on a first-parent history. A tag is the fold of its delta chain.      *)
(* - `sync` (ensure_tag) writes a delta for HEAD on top of the latest      *)
(*   tagged ancestor: a full rebuild when the fingerprint of the base      *)
(*   differs from the binary (D7 fingerprint rule, graph/affected.rs),     *)
(*   else a rebuild of the changed files only (Affected::Keys).            *)
(* - The old binary cannot decode a TYPE_REF record ("unknown edge         *)
(*   kind"), so it fails closed on a chain that holds one.                 *)
(* - `watch` writes WORKING.jsonl against the tag of HEAD; an empty        *)
(*   result removes it.                                                    *)
(*                                                                         *)
(* Abstraction: a file partition is [c |-> content, tr |-> TYPE_REF].      *)
(* The old binary extracts tr = FALSE, the new binary tr = TRUE.           *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS Files,      \* file paths
          MaxCommits, \* bound on the first-parent history
          SameFP,     \* TRUE: the binaries share a fingerprint (no D8 bumps)
          Mixed       \* TRUE: the old binary still runs after the upgrade

ASSUME MaxCommits \in Nat \ {0} /\ Files # {} /\ SameFP \in BOOLEAN /\ Mixed \in BOOLEAN

Bins == {"old", "new"}
Vals == {0, 1}
Commits == 1..MaxCommits
FP(b) == IF b = "old" \/ SameFP THEN "fp_old" ELSE "fp_new"
Part == [c : Vals, tr : BOOLEAN]
Graph == [Files -> Part]

\* The full index of the content `cont` by binary `b`.
Build(b, cont) == [f \in Files |-> [c |-> cont[f], tr |-> (b = "new")]]
HasTR(g) == \E f \in Files : g[f].tr

Zero == [f \in Files |-> 0]
NoTag == [g |-> Build("old", Zero), fp |-> "fp_old", by |-> "old", chainTR |-> FALSE]
NoWorking == [has |-> FALSE, g |-> Build("old", Zero), fp |-> "fp_old", by |-> "old"]

VARIABLES phase,   \* "old" before the upgrade, "new" after it
          head,    \* the source HEAD commit
          content, \* content[k][f]: the bytes of f at commit k (chosen up front)
          tagged,  \* the tagged commits
          tg,      \* tg[k]: the folded tag of commit k (chainTR: a TYPE_REF record in the chain)
          working  \* the fold of WORKING.jsonl on the tag of HEAD

vars == <<phase, head, content, tagged, tg, working>>

Running == IF phase = "old" THEN {"old"}
           ELSE IF Mixed THEN Bins ELSE {"new"}

\* The latest tagged first-parent ancestor of k, or 0.
Base(k) == LET anc == {j \in tagged : j < k} IN
           IF anc = {} THEN 0 ELSE CHOOSE j \in anc : \A i \in anc : i <= j

TypeOK ==
  /\ phase \in {"old", "new"}
  /\ head \in Commits
  /\ content \in [Commits -> [Files -> Vals]]
  /\ tagged \subseteq 1..head
  /\ \A k \in tagged : tg[k].g \in Graph /\ tg[k].by \in Bins /\ tg[k].chainTR \in BOOLEAN
  /\ working.has \in BOOLEAN /\ working.g \in Graph

Init ==
  /\ phase = "old"
  /\ head = 1
  /\ content \in [Commits -> [Files -> Vals]]
  /\ tagged = {}
  /\ tg = [k \in Commits |-> NoTag]
  /\ working = NoWorking

\* `sync::ensure_tag` by binary b for HEAD.
Sync(b) ==
  /\ b \in Running
  /\ head \notin tagged
  /\ LET kb == Base(head) IN
       IF kb = 0
       THEN tg' = [tg EXCEPT ![head] =
                     [g |-> Build(b, content[head]), fp |-> FP(b), by |-> b,
                      chainTR |-> (b = "new")]]
       ELSE LET base == tg[kb]
                g == IF base.fp # FP(b)
                     THEN Build(b, content[head])          \* Affected::All
                     ELSE [f \in Files |->                 \* Affected::Keys
                             IF content[head][f] # content[kb][f]
                             THEN Build(b, content[head])[f]
                             ELSE base.g[f]]
            IN /\ ~(b = "old" /\ base.chainTR)             \* fail closed
               /\ tg' = [tg EXCEPT ![head] =
                           [g |-> g, fp |-> FP(b), by |-> b,
                            chainTR |-> base.chainTR \/ HasTR(g)]]
  /\ tagged' = tagged \cup {head}
  /\ UNCHANGED <<phase, head, content, working>>

\* One `watch` cycle by binary b over a clean worktree.
Watch(b) ==
  /\ b \in Running
  /\ head \in tagged
  /\ ~(b = "old" /\ tg[head].chainTR)                      \* fail closed
  /\ working' = IF tg[head].fp = FP(b)
                THEN NoWorking                             \* empty records: remove
                ELSE [has |-> TRUE, g |-> Build(b, content[head]),
                      fp |-> FP(b), by |-> b]              \* Affected::All
  /\ UNCHANGED <<phase, head, content, tagged, tg>>

\* A new source commit; the stale WORKING.jsonl goes (F1, F6).
Commit ==
  /\ head < MaxCommits
  /\ head' = head + 1
  /\ working' = NoWorking
  /\ UNCHANGED <<phase, content, tagged, tg>>

Upgrade ==
  /\ phase = "old"
  /\ phase' = "new"
  /\ UNCHANGED <<head, content, tagged, tg, working>>

Next == Upgrade \/ Commit \/ \E b \in Bins : Sync(b) \/ Watch(b)

\* The new binary runs both `sync` (git hooks) and the `watch` loop.
Spec == Init /\ [][Next]_vars /\ WF_vars(Sync("new")) /\ WF_vars(Watch("new"))
\* No `watch` loop: only `sync` runs, and nobody has to commit again.
SpecNoWatch == Init /\ [][Next]_vars /\ WF_vars(Sync("new"))

\* The view that `serve` folds: the tag of HEAD plus WORKING.jsonl.
View == IF working.has THEN working.g ELSE tg[head].g

(***************************************************************************)
(* Safety                                                                  *)
(***************************************************************************)
\* "Fold equals full index": each tag is the full index of its commit by
\* the binary that wrote it.
FoldEqualsIndex == \A k \in tagged : tg[k].g = Build(tg[k].by, content[k])
\* No tag holds TYPE_REF edges for some partitions only.
NoPartialGraph == \A k \in tagged : HasTR(tg[k].g) => \A f \in Files : tg[k].g[f].tr
WorkingEqualsIndex == working.has => working.g = Build(working.by, content[head])
\* Same fingerprint and same content give the same graph (graph commit ids).
FingerprintDeterminesGraph ==
  \A j, k \in tagged : (tg[j].fp = tg[k].fp /\ content[j] = content[k]) => tg[j].g = tg[k].g
\* The old binary never writes on top of a chain with a TYPE_REF record.
OldFailsClosed ==
  /\ \A k \in tagged : HasTR(tg[k].g) => tg[k].chainTR
  /\ \A k \in tagged : tg[k].by = "old" => ~tg[k].chainTR

(***************************************************************************)
(* Liveness                                                                *)
(***************************************************************************)
\* After the upgrade, the served view of HEAD holds TYPE_REF edges again
\* and again (D6: "the fold then equals a full index again").
UpgradeReachesView == (phase = "new") ~> (head \in tagged /\ \A f \in Files : View[f].tr)
=============================================================================
