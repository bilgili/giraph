------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-backfill-all: the target loop of `giraph backfill --all`.        *)
(*                                                                         *)
(* Models design D1 (targets = `git rev-list --topo-order --reverse HEAD`  *)
(* minus the tagged commits), D4 (tags are the only state; another writer  *)
(* such as a hook or a fetch adoption may tag a commit between two loop    *)
(* steps), the F4 HEAD repair of `backfill.rs`, the D8 acceptance rule     *)
(* (a rejected tag is never a base, F7), and the empty-delta alias (AC-11) *)
(* of `sync::ensure_tag`.                                                  *)
(*                                                                         *)
(* EnsureTag(s): when `s` has no tag, the base is the first commit on the  *)
(* first-parent chain of `s`, `s` excluded, that has an ACCEPTED tag; no   *)
(* such commit gives a root delta. The new tag of `s` points at a new      *)
(* graph commit, or (alias) at the graph commit of the base.               *)
(*                                                                         *)
(* The commit DAG is fixed and is the one that `git` 2.54 builds in the    *)
(* review scratch repository:                                              *)
(*                                                                         *)
(*     c0 - c1 ------- m - c3 - m2      HEAD = m2                          *)
(*            \       /         /                                          *)
(*             s1 - s2      r0 - r1     (r0: second root)                  *)
(*                                                                         *)
(* m = merge(c1, s2), m2 = merge(c3, r1); the first parent is listed       *)
(* first in Parents.                                                       *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
    Mode,      \* target order: "topo" | "skew" | "noreverse" | "fponly"
    MaxHooks,  \* how many times another writer may tag an untagged commit
               \* between two steps (0: no other writer); a bound keeps TLC fast
    Rejected,  \* TRUE: a subset of the start tags fails the D8 rule
    F4First,   \* TRUE: F4 repairs HEAD before the target read (backfill.rs today)
    Alias      \* TRUE: ensure_tag may write an empty-delta alias

None == "none"
Tip  == "m2"
Commits == {"c0", "c1", "s1", "s2", "m", "c3", "r0", "r1", "m2"}

Parents ==
       ("c0" :> << >>)
    @@ ("c1" :> <<"c0">>)
    @@ ("s1" :> <<"c1">>)
    @@ ("s2" :> <<"s1">>)
    @@ ("m"  :> <<"c1", "s2">>)
    @@ ("c3" :> <<"m">>)
    @@ ("r0" :> << >>)
    @@ ("r1" :> <<"r0">>)
    @@ ("m2" :> <<"c3", "r1">>)

FP(c) == IF Parents[c] = << >> THEN None ELSE Parents[c][1]

Range(q) == {q[i] : i \in DOMAIN q}

\* First-parent ancestors of c, c excluded, nearest first
\* (`first_parents(s).skip(1)` in sync::ensure_tag).
RECURSIVE FPAnc(_)
FPAnc(c) == IF FP(c) = None THEN << >> ELSE <<FP(c)>> \o FPAnc(FP(c))

\* Every commit reachable from c, c included.
RECURSIVE Reach(_)
Reach(c) == {c} \cup UNION {Reach(p) : p \in Range(Parents[c])}

\* The first element of q that is in acc, else None.
RECURSIVE FirstIn(_, _)
FirstIn(q, acc) ==
    IF q = << >> THEN None
    ELSE IF Head(q) \in acc THEN Head(q) ELSE FirstIn(Tail(q), acc)

\* The source orders. "topo", "skew" and "noreverse" are verbatim outputs of
\* git 2.54 on the scratch repository; "skew" gives s1 and s2 committer
\* dates older than c1 (clock skew).
Order ==
    CASE Mode = "topo"      -> <<"c0", "c1", "s1", "s2", "m", "c3", "r0", "r1", "m2">>
           \* git rev-list --topo-order --reverse HEAD
      [] Mode = "skew"      -> <<"c0", "s1", "s2", "r0", "c1", "m", "c3", "r1", "m2">>
           \* git rev-list --reverse HEAD (default order, clock skew)
      [] Mode = "noreverse" -> <<"m2", "r1", "c3", "m", "s2", "s1", "c1", "r0", "c0">>
           \* git rev-list --topo-order HEAD (no --reverse)
      [] Mode = "fponly"    -> <<"c0", "c1", "m", "c3", "m2">>
           \* git rev-list --first-parent --reverse HEAD (today's scope)

VARIABLES
    tagged,    \* commits with a tag refs/tags/src/<c> (accepted or not)
    rejected,  \* commits whose tag fails the D8 rule (fixed at start)
    base,      \* base_source_sha of the tag written for c ("pre": start tag)
    pgr,       \* parent_graph_rev of the delta of c (None: root or alias)
    graph,     \* the graph commit that the tag of c points at, named by owner
    alias,     \* TRUE when the tag of c is an empty-delta alias
    writer,    \* "pre" | "f4" | "loop" | "hook" | "-"
    tagged0,   \* tags at the start (for I3)
    graph0,    \* tag targets at the start (for I3)
    targets,   \* the target list, read once
    pc,        \* index of the next target
    phase,     \* "f4" | "select" | "loop" | "f4post" | "done" | "failed"
    hooks      \* steps taken by the other writer so far

tagVars == <<tagged, base, pgr, graph, alias, writer>>
vars == <<tagged, rejected, base, pgr, graph, alias, writer,
          tagged0, graph0, targets, pc, phase, hooks>>

Untagged(t) == SelectSeq(Order, LAMBDA c : c \notin t)

-----------------------------------------------------------------------------
(* sync::ensure_tag(s) for an untagged s, written by `who`.               *)
EnsureTag(s, who) ==
    LET b == FirstIn(FPAnc(s), tagged \ rejected) IN
    \E a \in (IF Alias /\ b # None THEN {FALSE, TRUE} ELSE {FALSE}) :
        /\ tagged' = tagged \cup {s}
        /\ base'   = [base   EXCEPT ![s] = b]
        /\ pgr'    = [pgr    EXCEPT ![s] = IF a \/ b = None THEN None ELSE graph[b]]
        /\ graph'  = [graph  EXCEPT ![s] = IF a THEN graph[b] ELSE s]
        /\ alias'  = [alias  EXCEPT ![s] = a]
        /\ writer' = [writer EXCEPT ![s] = who]

\* ensure_tag on a tagged commit: accept_tag, or a conflict error.
Visit(s, who) ==
    IF s \in tagged
    THEN IF s \in rejected
         THEN /\ phase' = "failed"
              /\ UNCHANGED tagVars
         ELSE UNCHANGED tagVars
    ELSE EnsureTag(s, who)

Init ==
    /\ tagged   \in SUBSET Commits
    /\ rejected \in (IF Rejected THEN SUBSET tagged ELSE {{}})
    /\ base   = [c \in Commits |-> IF c \in tagged THEN "pre" ELSE None]
    /\ pgr    = [c \in Commits |-> None]
    /\ graph  = [c \in Commits |-> IF c \in tagged THEN c ELSE None]
    /\ alias  = [c \in Commits |-> FALSE]
    /\ writer = [c \in Commits |-> IF c \in tagged THEN "pre" ELSE "-"]
    /\ tagged0 = tagged
    /\ graph0  = graph
    /\ phase   = IF F4First THEN "f4" ELSE "loop"
    /\ targets = IF F4First THEN << >> ELSE Untagged(tagged)
    /\ pc      = 1
    /\ hooks   = 0

\* F4 before the target read: sync::run(repo, &[], ...) repairs HEAD.
F4Pre ==
    /\ phase = "f4"
    /\ Visit(Tip, "f4")
    /\ phase' = IF Tip \in rejected THEN "failed" ELSE "select"
    /\ UNCHANGED <<rejected, tagged0, graph0, targets, pc>>

\* The target read: topo order minus the tags read now (D1).
Select ==
    /\ phase = "select"
    /\ targets' = Untagged(tagged)
    /\ pc' = 1
    /\ phase' = "loop"
    /\ UNCHANGED <<tagVars, rejected, tagged0, graph0>>

\* One target under the graph lock: ensure_tag, note, unlock.
Loop ==
    /\ phase = "loop"
    /\ IF pc > Len(targets)
       THEN /\ phase' = IF F4First THEN "done" ELSE "f4post"
            /\ UNCHANGED <<tagVars, pc>>
       ELSE /\ Visit(targets[pc], "loop")
            /\ pc' = pc + 1
            /\ IF targets[pc] \in rejected THEN TRUE ELSE UNCHANGED phase
    /\ UNCHANGED <<rejected, tagged0, graph0, targets>>

\* F4 after the loop (the variant this review recommends for --all).
F4Post ==
    /\ phase = "f4post"
    /\ Visit(Tip, "f4")
    /\ phase' = IF Tip \in rejected THEN "failed" ELSE "done"
    /\ UNCHANGED <<rejected, tagged0, graph0, targets, pc>>

\* A hook (or a fetch adoption) tags an untagged commit between two steps.
Hook ==
    /\ hooks < MaxHooks
    /\ phase \in {"f4", "select", "loop", "f4post"}
    /\ \E c \in Commits \ tagged : EnsureTag(c, "hook")
    /\ hooks' = hooks + 1
    /\ UNCHANGED <<rejected, tagged0, graph0, targets, pc, phase>>

Stop ==
    /\ phase \in {"done", "failed"}
    /\ UNCHANGED vars

Run == (F4Pre \/ Select \/ Loop \/ F4Post) /\ UNCHANGED hooks

Next == Run \/ Hook \/ Stop

Spec == Init /\ [][Next]_vars /\ WF_vars(Run)

-----------------------------------------------------------------------------
(* Properties.                                                             *)

TypeOK ==
    /\ tagged \subseteq Commits
    /\ rejected \subseteq tagged
    /\ phase \in {"f4", "select", "loop", "f4post", "done", "failed"}
    /\ pc \in 1..(Len(Order) + 1)
    /\ hooks \in 0..MaxHooks

\* I1 (as the design writes it): when the loop reaches s, the first parent
\* of s has a tag.
I1 ==
    (phase = "loop" /\ pc <= Len(targets) /\ FP(targets[pc]) # None)
        => FP(targets[pc]) \in tagged

\* I1 with the D8 rule: the first parent has an ACCEPTED tag. Only this
\* form makes ensure_tag pick the first parent as the base.
I1Accepted ==
    (phase = "loop" /\ pc <= Len(targets) /\ FP(targets[pc]) # None)
        => FP(targets[pc]) \in tagged \ rejected

\* I2: after the run, every commit reachable from HEAD has a tag.
I2 == phase = "done" => Reach(Tip) \subseteq tagged

\* I3: the tags present at the start do not change (create-only, v1 D8).
I3 == \A c \in tagged0 : c \in tagged /\ graph[c] = graph0[c] /\ writer[c] = "pre"

\* The claim of D1 and of the spec scenario, restricted to `writers`:
\* the delta of c has base_source_sha = first parent of c and
\* parent_graph_rev = the graph commit of the first parent's tag (which is
\* the grandparent's graph commit when the first parent is an alias); an
\* alias points at that same graph commit; a root commit gets a root delta.
BaseIsFirstParent(writers) ==
    \A c \in Commits :
        writer[c] \in writers =>
            IF FP(c) = None
            THEN base[c] = None /\ pgr[c] = None
            ELSE /\ base[c] = FP(c)
                 /\ IF alias[c] THEN graph[c] = graph[FP(c)]
                                ELSE pgr[c] = graph[FP(c)]

LoopBaseIsFirstParent == BaseIsFirstParent({"loop"})
OwnBaseIsFirstParent  == BaseIsFirstParent({"loop", "f4"})  \* every delta of this run
RunBaseIsFirstParent  == BaseIsFirstParent({"loop", "f4", "hook"})

Termination == <>(phase \in {"done", "failed"})
=============================================================================
