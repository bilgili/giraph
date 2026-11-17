------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-multi-repo-graph: design review model (task 1.2).                   *)
(*                                                                         *)
(* One server process holds one Server per repository (D1). Each Server    *)
(* has its own view, its own advance lock, and its own index store slot    *)
(* (D4). At the open, each Server prunes the slots of its store namespace  *)
(* whose graph worktree is gone (serve::Server::prune_slots: same ns, not  *)
(* "main", not a live linked worktree of ITS graph repository). A tool     *)
(* call runs one on_view step per repository, one after the other (D5,     *)
(* D7): resolve the view, advance the slot, read the part. Hooks commit    *)
(* and tag at any time.                                                    *)
(*                                                                         *)
(* Scenario "separate": each repository has its own store location (the   *)
(* default `sqlite:` gives <graph common dir>/giraph/index).               *)
(* Scenario "shared": both repositories share one store location (one      *)
(* `--store sqlite:<dir>`, or one GIRAPH_INDEX_NAMESPACE on a network      *)
(* store) with different slot ids: app serves its main worktree, core is   *)
(* the default repository of D3 and serves the linked worktree "w1".       *)
(*                                                                         *)
(* Rule "design": D4 refuses two equal (location, slot id) identities.     *)
(* Rule "fix":    the review fix: refuse two equal locations (namespaces). *)
(*                                                                         *)
(* Bounds: 2 repositories, MaxC commits each, 2 concurrent tool calls.     *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets

CONSTANTS Scenario, Rule, MaxC

ASSUME Scenario \in {"separate", "shared"} /\ Rule \in {"design", "fix"}
ASSUME MaxC \in 1..4

Repos == {"app", "core"}
Req   == {"q1", "q2"}
\* q1: impact of a core node with dependents true: home core, then app (D7).
\* q2: graph_status with repo "*": the parts in name order (D7).
Order == [q \in Req |-> IF q = "q1" THEN <<"core", "app">> ELSE <<"app", "core">>]
Kind  == [q \in Req |-> IF q = "q1" THEN "dependents" ELSE "star"]
Home(q) == Order[q][1]
\* Multi::open opens the repositories in name order (D3).
OpenOrder == <<"app", "core">>

Loc(r)  == IF Scenario = "shared" THEN "dir" ELSE r
Wt(r)   == IF Scenario = "shared" /\ r = "core" THEN "w1" ELSE "main"
\* The live linked graph worktrees of the graph repository of r.
Live(r) == IF Wt(r) = "main" THEN {} ELSE {Wt(r)}
Key(r)  == <<Loc(r), Wt(r)>>
Keys    == {Key(r) : r \in Repos}

\* The D4 start check.
Accepted ==
    \A r1, r2 \in Repos : r1 # r2 =>
        IF Rule = "design" THEN Key(r1) # Key(r2) ELSE Loc(r1) # Loc(r2)

Max(S) == CHOOSE m \in S : \A x \in S : x <= m

Final == {"done", "busy", "error", "timeout"}

VARIABLES
    phase,   \* "start", "opening", "serving", "refused"
    nOpen,   \* the number of opened Servers
    head,    \* [Repos -> 1..MaxC]: source HEAD (linear first-parent history)
    tags,    \* [Repos -> SUBSET 1..MaxC]: accepted tags
    store,   \* [Keys -> 0..MaxC]: the graph commit a slot holds; 0 = no slot
    writer,  \* [Keys -> Repos]: ghost: the last Server that wrote or dropped the slot
    pc,      \* [Req -> phase of the call]
    idx,     \* [Req -> index of the current part]
    view,    \* [Req -> [Repos -> 0..MaxC]]: the view map of the answer
    part,    \* [Req -> [Repos -> -1..MaxC]]: the commit a part was read at; -1 = error part
    from,    \* [Req -> [Repos -> 0..MaxC]]: the home commit the link targets came from
    tries    \* [Req -> 0..1]: read_at retries

vars == <<phase, nOpen, head, tags, store, writer, pc, idx, view, part, from, tries>>
reqVars == <<pc, idx, view, part, from, tries>>

TypeOK ==
    /\ phase \in {"start", "opening", "serving", "refused"}
    /\ nOpen \in 0..Len(OpenOrder)
    /\ head \in [Repos -> 1..MaxC]
    /\ tags \in [Repos -> SUBSET (1..MaxC)]
    /\ store \in [Keys -> 0..MaxC]
    /\ writer \in [Keys -> Repos]
    /\ pc \in [Req -> {"idle", "resolve", "advance", "read"} \cup Final]
    /\ idx \in [Req -> 1..2]
    /\ view \in [Req -> [Repos -> 0..MaxC]]
    /\ part \in [Req -> [Repos -> -1..MaxC]]
    /\ from \in [Req -> [Repos -> 0..MaxC]]
    /\ tries \in [Req -> 0..1]

Init ==
    /\ phase = "start"
    /\ nOpen = 0
    /\ head = [r \in Repos |-> 1]
    /\ tags = [r \in Repos |-> {1}]
    \* An earlier session left graph commit 1 in each slot.
    /\ store = [k \in Keys |-> 1]
    /\ writer = [k \in Keys |-> CHOOSE r \in Repos : Key(r) = k]
    /\ pc = [q \in Req |-> "idle"]
    /\ idx = [q \in Req |-> 1]
    /\ view = [q \in Req |-> [r \in Repos |-> 0]]
    /\ part = [q \in Req |-> [r \in Repos |-> 0]]
    /\ from = [q \in Req |-> [r \in Repos |-> 0]]
    /\ tries = [q \in Req |-> 0]

\* workspace::load and the D3/D4 checks.
Start ==
    /\ phase = "start"
    /\ phase' = IF Accepted THEN "opening" ELSE "refused"
    /\ UNCHANGED <<nOpen, head, tags, store, writer, reqVars>>

\* Server::open_flags, then prune_slots of that Server.
Open ==
    /\ phase = "opening"
    /\ LET r    == OpenOrder[nOpen + 1]
           gone == {k \in Keys : k[1] = Loc(r) /\ k[2] # "main" /\ k[2] \notin Live(r)}
       IN /\ store' = [k \in Keys |-> IF k \in gone THEN 0 ELSE store[k]]
          /\ writer' = [k \in Keys |-> IF k \in gone THEN r ELSE writer[k]]
    /\ nOpen' = nOpen + 1
    /\ phase' = IF nOpen + 1 = Len(OpenOrder) THEN "serving" ELSE "opening"
    /\ UNCHANGED <<head, tags, reqVars>>

\* A source commit, and the post-commit hook that tags it.
Commit(r) ==
    /\ head[r] < MaxC
    /\ head' = [head EXCEPT ![r] = @ + 1]
    /\ UNCHANGED <<phase, nOpen, tags, store, writer, reqVars>>

Tag(r) ==
    /\ head[r] \notin tags[r]
    /\ tags' = [tags EXCEPT ![r] = @ \cup {head[r]}]
    /\ UNCHANGED <<phase, nOpen, head, store, writer, reqVars>>

Cur(q) == Order[q][idx[q]]

NextPart(q) ==
    IF idx[q] = Len(Order[q])
    THEN /\ pc' = [pc EXCEPT ![q] = "done"]
         /\ UNCHANGED idx
    ELSE /\ pc' = [pc EXCEPT ![q] = "resolve"]
         /\ idx' = [idx EXCEPT ![q] = @ + 1]

\* D6: the home part of a dependents call fails the call; any other part
\* becomes {"error": ...} and the call goes on.
FailPart(q, outcome) ==
    IF Kind[q] = "dependents" /\ idx[q] = 1
    THEN /\ pc' = [pc EXCEPT ![q] = outcome]
         /\ UNCHANGED <<idx, part>>
    ELSE /\ part' = [part EXCEPT ![q][Cur(q)] = -1]
         /\ NextPart(q)

Begin(q) ==
    /\ phase = "serving"
    /\ pc[q] = "idle"
    /\ pc' = [pc EXCEPT ![q] = "resolve"]
    /\ UNCHANGED <<phase, nOpen, head, tags, store, writer, idx, view, part, from, tries>>

\* view::resolve: the tag of HEAD, else of its nearest tagged ancestor.
Resolve(q) ==
    /\ pc[q] = "resolve"
    /\ LET r == Cur(q)
           t == {c \in tags[r] : c <= head[r]}
       IN IF t = {}
          THEN /\ FailPart(q, "error")
               /\ UNCHANGED <<view, tries>>
          ELSE /\ view' = [view EXCEPT ![q][r] = Max(t)]
               /\ tries' = [tries EXCEPT ![q] = 0]
               /\ pc' = [pc EXCEPT ![q] = "advance"]
               /\ UNCHANGED <<idx, part>>
    /\ UNCHANGED <<phase, nOpen, head, tags, store, writer, from>>

\* advance::read_at: lock, ensure (advance or reset), unlock. One step: the
\* advance lock of the Server serializes it.
Advance(q) ==
    /\ pc[q] = "advance"
    /\ LET r == Cur(q) IN
       /\ store' = [store EXCEPT ![Key(r)] = view[q][r]]
       /\ writer' = [writer EXCEPT ![Key(r)] = r]
    /\ pc' = [pc EXCEPT ![q] = "read"]
    /\ UNCHANGED <<phase, nOpen, head, tags, idx, view, part, from, tries>>

\* The read transaction: it answers only when the slot holds the view.
\* A dependent part takes its link targets from the home part (D7).
Read(q) ==
    /\ pc[q] = "read"
    /\ LET r == Cur(q) IN
       IF store[Key(r)] = view[q][r]
       THEN /\ part' = [part EXCEPT ![q][r] = store[Key(r)]]
            /\ from' = [from EXCEPT ![q][r] = IF idx[q] > 1 /\ Kind[q] = "dependents" THEN part[q][Home(q)] ELSE 0]
            /\ NextPart(q)
            /\ UNCHANGED tries
       ELSE IF tries[q] = 0
            THEN /\ tries' = [tries EXCEPT ![q] = 1]
                 /\ pc' = [pc EXCEPT ![q] = "advance"]
                 /\ UNCHANGED <<idx, part, from>>
            ELSE /\ FailPart(q, "busy")
                 /\ UNCHANGED <<tries, from>>
    /\ UNCHANGED <<phase, nOpen, head, tags, store, writer, view>>

\* The deadline or notifications/cancelled drops the call (no lock is held
\* between steps, so nothing leaks).
Cancel(q) ==
    /\ pc[q] \in {"resolve", "advance", "read"}
    /\ pc' = [pc EXCEPT ![q] = "timeout"]
    /\ UNCHANGED <<phase, nOpen, head, tags, store, writer, idx, view, part, from, tries>>

Halt ==
    /\ phase = "refused" \/ \A q \in Req : pc[q] \in Final
    /\ UNCHANGED vars

Next ==
    \/ Start \/ Open \/ Halt
    \/ \E r \in Repos : Commit(r) \/ Tag(r)
    \/ \E q \in Req : Begin(q) \/ Resolve(q) \/ Advance(q) \/ Read(q) \/ Cancel(q)

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Start) /\ WF_vars(Open)
    /\ \A q \in Req : WF_vars(Begin(q)) /\ WF_vars(Resolve(q))
                      /\ WF_vars(Advance(q)) /\ WF_vars(Read(q))

-----------------------------------------------------------------------------
(* Safety *)

\* D8: a hook, an advance, or a prune of repository a never touches the slot
\* of repository b.
Isolation ==
    phase \in {"opening", "serving"} => \A r \in Repos : writer[Key(r)] = r

\* Each part comes from the graph commit that the view map reports for it.
PartMatchesView ==
    \A q \in Req, r \in Repos : part[q][r] > 0 => part[q][r] = view[q][r]

\* Each reported view is an accepted tag at or below HEAD.
ViewIsAccepted ==
    \A q \in Req, r \in Repos :
        view[q][r] > 0 => view[q][r] \in tags[r] /\ view[q][r] <= head[r]

\* The link targets of a dependent part come from the home part of the same
\* answer.
LinksFromReportedHome ==
    \A q \in Req : Kind[q] = "dependents" =>
        \A k \in 2..Len(Order[q]) :
            LET r == Order[q][k] IN
            part[q][r] > 0 => /\ part[q][Home(q)] > 0
                              /\ from[q][r] = part[q][Home(q)]

\* A slot holds nothing or an accepted graph commit, also after a cancel.
SlotValid ==
    phase = "serving" => \A r \in Repos : store[Key(r)] = 0 \/ store[Key(r)] \in tags[r]

(* Liveness *)

\* Each call ends with an answer, index busy, an error, or a timeout.
Termination == <>(phase = "refused" \/ \A q \in Req : pc[q] \in Final)
=============================================================================
