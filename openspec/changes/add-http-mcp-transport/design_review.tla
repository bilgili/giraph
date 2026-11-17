------------------------- MODULE design_review -------------------------
(***************************************************************************)
(* Design review of add-http-mcp-transport D5 (task 1.4).                  *)
(*                                                                         *)
(* design.cfg uses MaxEntries = 3 with 3 projects, so each project gets    *)
(* exactly one entry id and an evicted project can never come back. This   *)
(* module reuses design.tla and adds the checks that need a re-insert:     *)
(*                                                                         *)
(*  - OneLivePerProject: at most one live entry (Arc not dropped) for one  *)
(*    project. Two live entries are two Servers on the same index slot,    *)
(*    with two advance mutexes, two fold caches, and two opens.            *)
(*  - LiveBound: the live entries stay within Cap (the "8 sessions" memory *)
(*    ceiling of D5).                                                      *)
(*  - LiveBoundCalls: the weaker bound Cap + |Calls|.                      *)
(*                                                                         *)
(* SpecR is the proposed fix: the registry keeps a Weak of each evicted    *)
(* cell. A lookup miss first upgrades that Weak (under the mutex) and      *)
(* re-inserts the live entry; only a failed upgrade makes a new entry.     *)
(* Weak::upgrade is atomic against the drop of the last Arc, so a revived  *)
(* entry is never a dropped one.                                           *)
(***************************************************************************)
EXTENDS design

(* An entry is live while some Arc of it exists: the map (resident), a    *)
(* call (a holder), or its open task. An entry with none of the three is   *)
(* garbage: the model drops it in a later Drop step, but Rust drops it at  *)
(* once, and Weak::upgrade fails for it.                                   *)
Live(e) ==
    /\ cell[e] # "unused"
    /\ ~closed[e]
    /\ (e \in Resident \/ Holders(e) # {} \/ task[e])
LiveSet == {e \in Ids : Live(e)}

OneLivePerProject ==
    \A e1, e2 \in LiveSet : e1 # e2 => proj[e1] # proj[e2]

OpenOncePerProject ==
    \A e1, e2 \in Ids : (e1 # e2 /\ task[e1] /\ task[e2]) => proj[e1] # proj[e2]

LiveBound == Cardinality(LiveSet) <= Cap

LiveBoundCalls == Cardinality(LiveSet) <= Cap + Cardinality(Calls)

(* L1 of design.tla for SpecR: a revive puts an evicted entry back, so the *)
(* entry is dropped, or it is resident again.                              *)
EvictedDroppedR ==
    \A e \in Ids : (cell[e] # "unused" /\ e \notin Resident /\ Holders(e) = {})
        ~> (closed[e] \/ e \in Resident)

(* The fix: a miss revives a live evicted entry of p before it inserts.    *)
LookupR(c, p) ==
    /\ pc[c] = "idle"
    /\ LET hit  == {e \in Resident : proj[e] = p}
           dead == {e \in LiveSet \ Resident : proj[e] = p}
       IN
       IF hit # {}
       THEN LET e == CHOOSE x \in hit : TRUE IN
            /\ lru' = Append(Remove(lru, e), e)
            /\ UNCHANGED <<proj, cell, next>>
            /\ ref' = [ref EXCEPT ![c] = e]
       ELSE IF dead # {}
       THEN LET e == CHOOSE x \in dead : TRUE
                grown == Append(lru, e)
            IN /\ lru' = IF Len(grown) > Cap THEN Tail(grown) ELSE grown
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
    /\ pc' = [pc EXCEPT ![c] = "got"]
    /\ tried' = [tried EXCEPT ![c] = FALSE]
    /\ UNCHANGED <<closed, task>>

NextR ==
    \/ \E c \in Calls, p \in Projects : LookupR(c, p)
    \/ \E c \in Calls : BeginOpen(c) \/ Wait(c) \/ Resume(c) \/ Finish(c)
    \/ \E e \in Ids : EndOpen(e) \/ Drop(e)

SpecR ==
    /\ Init
    /\ [][NextR]_vars
    /\ \A e \in Ids : WF_vars(EndOpen(e)) /\ WF_vars(Drop(e))
    /\ \A c \in Calls : SF_vars(Resume(c)) /\ SF_vars(BeginOpen(c))
=============================================================================
