------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-branch-impact-tool: the fold cache lock (design D3, D5) beside the  *)
(* slot advance of add-mcp-query-server D8 in one server process.          *)
(*                                                                         *)
(* B: one branch_impact call. Its blocking closure holds the fold cache    *)
(*    mutex for BWork ticks (fold m, fold head, the walk). With            *)
(*    SharedLock, that mutex is Server::folds, the cache of the slot       *)
(*    advance, and B evicts the fold of the view (keep_only(m)). Without   *)
(*    it, B has a fold cache of its own (fix). With StopFlag, B checks a   *)
(*    stop flag every Phase ticks, as `history` does, and ends after its   *)
(*    deadline. The deadline of B drops only its future.                   *)
(* A, C: two later calls of other tools at the same view. The slot needs a *)
(*    reset fold (a branch switch, an empty memory: store, a poisoned      *)
(*    slot), so advance::ensure takes the tokio advance mutex and awaits   *)
(*    fold_of on the blocking pool, which takes Server::folds. A deadline  *)
(*    drops the future and the advance guard; the blocking fold stays and  *)
(*    its slot reset never runs.                                           *)
(*                                                                         *)
(* Time moves only when no instant step is enabled.                        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Deadline,    \* GIRAPH_MCP_DEADLINE_SECS, in ticks
    BWorks,      \* the possible ticks of the closure of B under its lock
    Phase,       \* the ticks between two stop checks of B
    AFold,       \* the ticks of the fold of the view (less than Deadline)
    Arrivals,    \* the possible arrival ticks of A and C
    MaxT,        \* the time bound of the model
    SharedLock,  \* TRUE: B uses Server::folds (the design as written)
    StopFlag     \* TRUE: B stops at a phase end after its deadline

Reqs == {"A", "C"}
None == "none"

VARIABLES
    arr,     \* the arrival tick of each request (fixed by Init)
    bwork,   \* the ticks of B (fixed by Init)
    clock,
    adv,     \* the holder of the tokio advance mutex
    folds,   \* the holder of Server::folds
    bpc, brem,
    rpc,     \* the future of each request
    task,    \* the blocking fold task of each request (it outlives the future)
    rem,     \* the ticks left of that task
    slot,    \* "behind": the slot needs a reset fold; "current"
    cached   \* the shared fold cache holds the fold of the view

vars == <<arr, bwork, clock, adv, folds, bpc, brem, rpc, task, rem, slot, cached>>

Init ==
    /\ arr \in [Reqs -> Arrivals] /\ bwork \in BWorks
    /\ clock = 0 /\ adv = None /\ folds = None
    /\ bpc = "wait" /\ brem = bwork
    /\ rpc = [r \in Reqs |-> "absent"]
    /\ task = [r \in Reqs |-> "none"]
    /\ rem = [r \in Reqs |-> 0]
    /\ slot = "behind" /\ cached = FALSE

-----------------------------------------------------------------------------
(* B, branch_impact *)

BTake ==
    /\ bpc = "wait"
    /\ IF SharedLock THEN folds = None /\ folds' = "B" /\ cached' = FALSE
                     ELSE UNCHANGED <<folds, cached>>
    /\ bpc' = "run"
    /\ UNCHANGED <<arr, bwork, clock, adv, brem, rpc, task, rem, slot>>

BRelease ==
    /\ IF SharedLock THEN folds' = None ELSE UNCHANGED folds
    /\ bpc' = "end"
    /\ UNCHANGED <<arr, bwork, clock, adv, brem, rpc, task, rem, slot, cached>>

BEnd == bpc = "run" /\ brem = 0 /\ BRelease

BStop ==
    /\ StopFlag /\ bpc = "run" /\ brem > 0
    /\ clock >= Deadline /\ (bwork - brem) % Phase = 0
    /\ BRelease

-----------------------------------------------------------------------------
(* A and C, tools with the slot advance *)

Arrive(r) ==
    /\ rpc[r] = "absent" /\ clock >= arr[r]
    /\ rpc' = [rpc EXCEPT ![r] = "wadv"]
    /\ UNCHANGED <<arr, bwork, clock, adv, folds, bpc, brem, task, rem, slot, cached>>

\* read_at: the advance mutex, then ensure. A current slot needs no fold.
TakeAdv(r) ==
    /\ rpc[r] = "wadv" /\ adv = None /\ clock < arr[r] + Deadline
    /\ IF slot = "current"
       THEN /\ rpc' = [rpc EXCEPT ![r] = "ok"]
            /\ UNCHANGED <<adv, task>>
       ELSE /\ adv' = r
            /\ rpc' = [rpc EXCEPT ![r] = "infold"]
            /\ task' = [task EXCEPT ![r] = "wait"]
    /\ UNCHANGED <<arr, bwork, clock, folds, bpc, brem, rem, slot, cached>>

\* fold_of on the blocking pool: Server::folds, then fold_at.
TaskTake(r) ==
    /\ task[r] = "wait" /\ folds = None
    /\ folds' = r
    /\ task' = [task EXCEPT ![r] = "run"]
    /\ rem' = [rem EXCEPT ![r] = IF cached THEN 0 ELSE AFold]
    /\ UNCHANGED <<arr, bwork, clock, adv, bpc, brem, rpc, slot, cached>>

\* keep_only(g); a live future resets the slot, releases the advance
\* mutex, and reads.
TaskEnd(r) ==
    /\ task[r] = "run" /\ rem[r] = 0
    /\ folds' = None /\ cached' = TRUE
    /\ task' = [task EXCEPT ![r] = "end"]
    /\ IF rpc[r] = "infold"
       THEN /\ slot' = "current" /\ adv' = None
            /\ rpc' = [rpc EXCEPT ![r] = "ok"]
       ELSE UNCHANGED <<slot, adv, rpc>>
    /\ UNCHANGED <<arr, bwork, clock, bpc, brem, rem>>

Timeout(r) ==
    /\ rpc[r] \in {"wadv", "infold"} /\ clock >= arr[r] + Deadline
    /\ rpc' = [rpc EXCEPT ![r] = "timeout"]
    /\ adv' = IF adv = r THEN None ELSE adv
    /\ UNCHANGED <<arr, bwork, clock, folds, bpc, brem, task, rem, slot, cached>>

-----------------------------------------------------------------------------
Instant ==
    \/ BTake \/ BEnd \/ BStop
    \/ \E r \in Reqs : Arrive(r) \/ TakeAdv(r) \/ TaskTake(r) \/ TaskEnd(r) \/ Timeout(r)

AllDone ==
    /\ bpc = "end"
    /\ \A r \in Reqs : rpc[r] \in {"ok", "timeout"} /\ task[r] \in {"none", "end"}

Tick ==
    /\ clock < MaxT /\ ~AllDone /\ ~ENABLED Instant
    /\ clock' = clock + 1
    /\ brem' = IF bpc = "run" /\ brem > 0 THEN brem - 1 ELSE brem
    /\ rem' = [r \in Reqs |-> IF task[r] = "run" /\ rem[r] > 0 THEN rem[r] - 1 ELSE rem[r]]
    /\ UNCHANGED <<arr, bwork, adv, folds, bpc, rpc, task, slot, cached>>

Terminated == (AllDone \/ clock = MaxT) /\ UNCHANGED vars

Next == Instant \/ Tick \/ Terminated

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ arr \in [Reqs -> Arrivals] /\ bwork \in BWorks
    /\ clock \in 0..MaxT
    /\ adv \in Reqs \cup {None}
    /\ folds \in Reqs \cup {"B", None}
    /\ bpc \in {"wait", "run", "end"}
    /\ rpc \in [Reqs -> {"absent", "wadv", "infold", "ok", "timeout"}]
    /\ task \in [Reqs -> {"none", "wait", "run", "end"}]

\* A tool whose own fold fits the deadline answers before the deadline,
\* also while a branch_impact call runs.
ServedInTime == \A r \in Reqs : rpc[r] # "timeout"

\* No lock cycle: within the time bound, every call and task ends.
NoStall == clock = MaxT => AllDone
=============================================================================
