---------------------------- MODULE design ----------------------------
(***************************************************************************)
(* add-http-mcp-transport D5, D6: the project registry and its view cache. *)
(*                                                                         *)
(* Abstraction of serve::registry:                                         *)
(*  - An entry is one `Arc<OnceCell<Arc<Session>>>` for one project. Each  *)
(*    insert makes a new entry id; an evicted id never comes back.         *)
(*  - `lru` is the map plus its use order (head = least recently used).    *)
(*    Lookup runs under the registry mutex: it finds or inserts the entry, *)
(*    moves it to the end, evicts the head above Cap, and clones the Arc   *)
(*    for the call (the lease), all in one step.                           *)
(*  - The open (Session::start) runs in its own task. The task holds the   *)
(*    entry until it ends. A call that waits for the cell does not own the *)
(*    open; a cancel of the call leaves the open running.                  *)
(*  - "closed" is the drop of the last Arc: the store closes then.         *)
(*  - LeaseOutsideLock = TRUE models the discarded design: the call takes  *)
(*    its lease in a second step after the mutex is released.             *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Projects, Calls, Cap, MaxEntries, LeaseOutsideLock

Ids == 1..MaxEntries
None == 0

VARIABLES
    lru,      \* Seq of entry ids, resident entries, head = LRU
    proj,     \* proj[e]: the project of entry e
    cell,     \* cell[e] \in {"unused","empty","opening","open"}
    closed,   \* closed[e]: the last Arc dropped
    task,     \* task[e]: an open task of e runs
    next,     \* the next free entry id
    pc,       \* pc[c] \in {"idle","found","got","waiting","running"}
    ref,      \* ref[c]: the entry that call c holds, or None
    tried     \* tried[c]: c ran one open attempt (tokio OnceCell waiter rule)

vars == <<lru, proj, cell, closed, task, next, pc, ref, tried>>

Resident == {lru[i] : i \in 1..Len(lru)}

Remove(s, e) == SelectSeq(s, LAMBDA x : x # e)

Holders(e) == {c \in Calls : ref[c] = e /\ pc[c] # "found"}

TypeOK ==
    /\ lru \in Seq(Ids)
    /\ proj \in [Ids -> Projects \cup {None}]
    /\ cell \in [Ids -> {"unused", "empty", "opening", "open"}]
    /\ closed \in [Ids -> BOOLEAN]
    /\ task \in [Ids -> BOOLEAN]
    /\ next \in 1..(MaxEntries + 1)
    /\ pc \in [Calls -> {"idle", "found", "got", "waiting", "running"}]
    /\ ref \in [Calls -> Ids \cup {None}]
    /\ tried \in [Calls -> BOOLEAN]

Init ==
    /\ lru = <<>>
    /\ proj = [e \in Ids |-> None]
    /\ cell = [e \in Ids |-> "unused"]
    /\ closed = [e \in Ids |-> FALSE]
    /\ task = [e \in Ids |-> FALSE]
    /\ next = 1
    /\ pc = [c \in Calls |-> "idle"]
    /\ ref = [c \in Calls |-> None]
    /\ tried = [c \in Calls |-> FALSE]

(* The registry mutex: find or insert, touch, evict above Cap. With the    *)
(* chosen design the lease (ref) is taken in the same step.                *)
Lookup(c, p) ==
    /\ pc[c] = "idle"
    /\ LET hit == {e \in Resident : proj[e] = p} IN
       IF hit # {}
       THEN LET e == CHOOSE x \in hit : TRUE IN
            /\ lru' = Append(Remove(lru, e), e)
            /\ UNCHANGED <<proj, cell, next>>
            /\ ref' = [ref EXCEPT ![c] = e]
       ELSE /\ next <= MaxEntries
            /\ LET e == next
                   grown == Append(lru, e)
               IN /\ proj' = [proj EXCEPT ![e] = p]
                  /\ cell' = [cell EXCEPT ![e] = "empty"]
                  /\ next' = next + 1
                  /\ lru' = IF Len(grown) > Cap THEN Tail(grown) ELSE grown
                  /\ ref' = [ref EXCEPT ![c] = e]
    /\ pc' = [pc EXCEPT ![c] = IF LeaseOutsideLock THEN "found" ELSE "got"]
    /\ tried' = [tried EXCEPT ![c] = FALSE]
    /\ UNCHANGED <<closed, task>>

(* The discarded design only: the clone of the Arc after the mutex. The    *)
(* entry can be dropped (closed) in between; the call then uses it.        *)
Lease(c) ==
    /\ pc[c] = "found"
    /\ pc' = [pc EXCEPT ![c] = "got"]
    /\ UNCHANGED <<lru, proj, cell, closed, task, next, ref, tried>>

(* get_or_try_init: the first caller of an empty cell spawns the open.     *)
BeginOpen(c) ==
    /\ pc[c] = "got"
    /\ LET e == ref[c] IN
       /\ cell[e] = "empty"
       /\ ~tried[c]
       /\ cell' = [cell EXCEPT ![e] = "opening"]
       /\ task' = [task EXCEPT ![e] = TRUE]
    /\ pc' = [pc EXCEPT ![c] = "waiting"]
    /\ tried' = [tried EXCEPT ![c] = TRUE]
    /\ UNCHANGED <<lru, proj, closed, next, ref>>

Wait(c) ==
    /\ pc[c] = "got"
    /\ cell[ref[c]] = "opening"
    /\ pc' = [pc EXCEPT ![c] = "waiting"]
    /\ UNCHANGED <<lru, proj, cell, closed, task, next, ref, tried>>

(* The open task ends: success or failure. A failure leaves the cell empty. *)
EndOpen(e) ==
    /\ task[e]
    /\ cell[e] = "opening"
    /\ \E ok \in BOOLEAN : cell' = [cell EXCEPT ![e] = IF ok THEN "open" ELSE "empty"]
    /\ task' = [task EXCEPT ![e] = FALSE]
    /\ UNCHANGED <<lru, proj, closed, next, pc, ref, tried>>

(* A waiter sees the cell again: open -> run; empty -> retry once, else a  *)
(* tool error.                                                             *)
Resume(c) ==
    /\ pc[c] \in {"waiting", "got"}
    /\ LET e == ref[c] IN
       \/ /\ cell[e] = "open"
          /\ pc' = [pc EXCEPT ![c] = "running"]
          /\ UNCHANGED <<ref, tried>>
       \/ /\ cell[e] = "empty"
          /\ pc[c] = "waiting"
          /\ ~tried[c]
          /\ pc' = [pc EXCEPT ![c] = "got"]
          /\ UNCHANGED <<ref, tried>>
       \/ /\ cell[e] = "empty"
          /\ tried[c]
          /\ pc' = [pc EXCEPT ![c] = "idle"]
          /\ ref' = [ref EXCEPT ![c] = None]
          /\ UNCHANGED tried
    /\ UNCHANGED <<lru, proj, cell, closed, task, next>>

(* The tool ends, the deadline fires, or the client cancels: the call      *)
(* drops its Arc. A cancel can come at any point after the lookup.         *)
Finish(c) ==
    /\ pc[c] \in {"found", "got", "waiting", "running"}
    /\ pc' = [pc EXCEPT ![c] = "idle"]
    /\ ref' = [ref EXCEPT ![c] = None]
    /\ UNCHANGED <<lru, proj, cell, closed, task, next, tried>>

(* The drop of the last Arc of an evicted entry.                           *)
Drop(e) ==
    /\ cell[e] # "unused"
    /\ e \notin Resident
    /\ ~closed[e]
    /\ ~task[e]
    /\ Holders(e) = {}
    /\ closed' = [closed EXCEPT ![e] = TRUE]
    /\ UNCHANGED <<lru, proj, cell, task, next, pc, ref, tried>>

Next ==
    \/ \E c \in Calls, p \in Projects : Lookup(c, p)
    \/ \E c \in Calls : Lease(c) \/ BeginOpen(c) \/ Wait(c) \/ Resume(c) \/ Finish(c)
    \/ \E e \in Ids : EndOpen(e) \/ Drop(e)

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A e \in Ids : WF_vars(EndOpen(e)) /\ WF_vars(Drop(e))
    \* SF on Resume and BeginOpen: the tokio OnceCell semaphore is FIFO, so
    \* a waiter gets its own attempt after a failed open of another call,
    \* before a later call starts a new open. No fairness on Finish: the
    \* liveness does not depend on the tool deadline.
    /\ \A c \in Calls : SF_vars(Resume(c)) /\ SF_vars(BeginOpen(c)) /\ WF_vars(Lease(c))

(* S1: the cache holds at most Cap views.                                  *)
ResidentBound == Len(lru) <= Cap

(* S2: one resident entry per project.                                     *)
OneEntryPerProject ==
    \A i, j \in 1..Len(lru) : i # j => proj[lru[i]] # proj[lru[j]]

(* S3: no call uses a dropped entry.                                       *)
NoUseAfterClose ==
    \A c \in Calls : pc[c] \in {"got", "waiting", "running"} => ~closed[ref[c]]

(* S4: a resident entry is never dropped.                                  *)
ResidentLive == \A e \in Resident : ~closed[e]

(* S5: at most one open task per entry, and only for an opening cell.      *)
OpenOnce == \A e \in Ids : task[e] => cell[e] = "opening"

(* L1: each evicted entry is dropped in the end.                           *)
EvictedDropped ==
    \A e \in Ids : (cell[e] # "unused" /\ e \notin Resident /\ Holders(e) = {})
        ~> closed[e]

(* L2: a call that waits for an open does not wait forever.                *)
NoStuckWait == \A c \in Calls : (pc[c] = "waiting") ~> (pc[c] # "waiting")
=============================================================================
