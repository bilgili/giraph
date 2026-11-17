------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-community-detection, design D6 and D7: the one-entry memo of        *)
(* Communities in Server, under concurrent tool calls, the tool deadline,  *)
(* a commit that moves the view, and another process that moves the       *)
(* shared index store slot.                                                *)
(*                                                                         *)
(* A graph commit is a number in Revs. The value `memo.v` is the graph     *)
(* commit whose data `detect` read, so `detect(memo.v)` is the stored      *)
(* value. The memo is sound when `memo.v = memo.k`.                        *)
(*                                                                         *)
(* Modes (constants):                                                      *)
(*   LoadMode     "call": design D7 as written. The call loads the         *)
(*                Projection from its own read transaction, then a         *)
(*                spawn_blocking task runs detect and writes the memo.     *)
(*                "own": a discarded fix. On a miss, one detached task     *)
(*                opens its own read transaction at the captured key       *)
(*                (read_at), loads, runs detect, and writes the memo.      *)
(*                "moved": the call moves its own read transaction into    *)
(*                one detached task that loads, runs detect, and writes.   *)
(*   SingleFlight TRUE: one compute gate per Server. A second miss waits   *)
(*                for the gate, then reads the memo again. In "call" mode  *)
(*                the call owns the guard during the load, and the guard   *)
(*                then moves into the spawn_blocking task (an owned guard  *)
(*                of an Arc<tokio::sync::Mutex>).                          *)
(*   KeyAtWrite   TRUE: bug variant. The task keys the put by the view at  *)
(*                write time, not by the key that the call captured.       *)
(*   LoadTimeout  TRUE: the load in the call ("call" mode) can take longer *)
(*                than the tool deadline. FALSE: the load always ends      *)
(*                inside the deadline (the D9 budget holds).               *)
(*                                                                         *)
(* The deadline ends a call only in a long phase (load, wait for the       *)
(* gate, wait for the task). The view and the advance are short here.      *)
(* A call slot starts again only when the task of its last miss ended;     *)
(* the second call slot covers a new call while an old task runs.          *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS Calls, MaxRev, MaxMoves, MaxTries, LoadMode, SingleFlight, KeyAtWrite, LoadTimeout

ASSUME LoadMode \in {"call", "own", "moved"}
Detached == LoadMode # "call"

Revs  == 1..MaxRev
NoRev == 0
Free  == "free"

VARIABLES head,   \* base.graph_rev of the view now
          slot,   \* the graph commit that the shared slot holds now
          moves,  \* slot moves by another process
          memo,   \* [k |-> key, v |-> graph commit whose data detect read]
          pc,     \* phase of each call
          key,    \* base.graph_rev that each call captured
          txn,    \* graph commit that the read transaction of the call holds
          task,   \* "none", "load" (detached modes), or "run" (detect + put)
          tdata,  \* graph commit of the Projection that the task works on
          result, \* graph commit whose Communities the call returned
          gate,   \* the call that holds the compute gate, or Free
          tries,  \* failed opens of the read_at of each call
          ttries  \* failed opens of the read_at of each task ("own" only)

vars == <<head, slot, moves, memo, pc, key, txn, task, tdata, result, gate, tries, ttries>>
fixed == <<tries, ttries>>

PCs   == {"idle", "advance", "open", "lookup", "load", "wait", "done"}
Tasks == {"none", "load", "run"}
RevOr == Revs \cup {NoRev}

TypeOK ==
    /\ head \in Revs /\ slot \in Revs /\ moves \in 0..MaxMoves
    /\ memo \in [k : RevOr, v : RevOr]
    /\ pc \in [Calls -> PCs]
    /\ key \in [Calls -> RevOr]
    /\ txn \in [Calls -> RevOr]
    /\ task \in [Calls -> Tasks]
    /\ tdata \in [Calls -> RevOr]
    /\ result \in [Calls -> RevOr]
    /\ gate \in Calls \cup {Free}
    /\ tries \in [Calls -> 0..MaxTries]
    /\ ttries \in [Calls -> 0..MaxTries]

Init ==
    /\ head = 1 /\ slot = 1 /\ moves = 0
    /\ memo = [k |-> NoRev, v |-> NoRev]
    /\ pc = [c \in Calls |-> "idle"]
    /\ key = [c \in Calls |-> NoRev]
    /\ txn = [c \in Calls |-> NoRev]
    /\ task = [c \in Calls |-> "none"]
    /\ tdata = [c \in Calls |-> NoRev]
    /\ result = [c \in Calls |-> NoRev]
    /\ gate = Free
    /\ tries = [c \in Calls |-> 0]
    /\ ttries = [c \in Calls |-> 0]

(* Server::base: the call captures base.graph_rev. *)
View(c) ==
    /\ pc[c] = "idle" /\ task[c] = "none"
    /\ pc' = [pc EXCEPT ![c] = "advance"]
    /\ key' = [key EXCEPT ![c] = head]
    /\ txn' = [txn EXCEPT ![c] = NoRev]
    /\ result' = [result EXCEPT ![c] = NoRev]
    /\ tries' = [tries EXCEPT ![c] = 0]
    /\ UNCHANGED <<head, slot, moves, memo, task, tdata, gate, ttries>>

(* advance::ensure under the advance mutex of the process. *)
Advance(c) ==
    /\ pc[c] = "advance"
    /\ slot' = key[c]
    /\ pc' = [pc EXCEPT ![c] = "open"]
    /\ UNCHANGED <<head, moves, memo, key, txn, task, tdata, result, gate, fixed>>

(* advance::read_at: a read transaction that holds the key (R1), else    *)
(* again; after MaxTries failed opens, the call ends: "index busy; retry". *)
Open(c) ==
    /\ pc[c] = "open"
    /\ IF slot = key[c]
          THEN /\ txn' = [txn EXCEPT ![c] = slot]
               /\ pc' = [pc EXCEPT ![c] = "lookup"]
               /\ UNCHANGED tries
          ELSE /\ tries' = [tries EXCEPT ![c] = tries[c] + 1]
               /\ pc' = [pc EXCEPT ![c] = IF tries[c] + 1 < MaxTries THEN "advance" ELSE "idle"]
               /\ UNCHANGED txn
    /\ UNCHANGED <<head, slot, moves, memo, key, task, tdata, result, gate, ttries>>

(* A memo hit returns the Arc with no read. *)
Hit(c) ==
    /\ pc[c] = "lookup" /\ memo.k = key[c]
    /\ result' = [result EXCEPT ![c] = memo.v]
    /\ pc' = [pc EXCEPT ![c] = "done"]
    /\ UNCHANGED <<head, slot, moves, memo, key, txn, task, tdata, gate, fixed>>

(* A miss. With the gate, a busy gate disables the step: the call waits, *)
(* and it reads the memo again when the gate is free.                    *)
Miss(c) ==
    /\ pc[c] = "lookup" /\ memo.k # key[c]
    /\ SingleFlight => gate = Free
    /\ gate' = IF SingleFlight THEN c ELSE gate
    /\ IF Detached
          THEN /\ task' = [task EXCEPT ![c] = "load"]
               /\ pc' = [pc EXCEPT ![c] = "wait"]
          ELSE /\ pc' = [pc EXCEPT ![c] = "load"]
               /\ UNCHANGED task
    /\ ttries' = [ttries EXCEPT ![c] = 0]
    /\ UNCHANGED <<head, slot, moves, memo, key, txn, tdata, result, tries>>

(* Design D7: query::analysis::load on the transaction of the call, then *)
(* spawn_blocking(detect). The gate guard moves into the task.           *)
Load(c) ==
    /\ pc[c] = "load"
    /\ tdata' = [tdata EXCEPT ![c] = txn[c]]
    /\ task' = [task EXCEPT ![c] = "run"]
    /\ pc' = [pc EXCEPT ![c] = "wait"]
    /\ UNCHANGED <<head, slot, moves, memo, key, txn, result, gate, fixed>>

(* "own": the detached task gets its own transaction by read_at at the    *)
(* captured key, so it moves the slot. "moved": the task loads from the  *)
(* transaction that the call moved into it, so it never moves the slot.  *)
TaskLoad(c) ==
    /\ task[c] = "load"
    /\ IF LoadMode = "moved" \/ slot = key[c]
          THEN /\ tdata' = [tdata EXCEPT ![c] = IF LoadMode = "moved" THEN txn[c] ELSE slot]
               /\ task' = [task EXCEPT ![c] = "run"]
               /\ UNCHANGED <<slot, pc, gate, ttries>>
          ELSE IF ttries[c] < MaxTries
          THEN /\ slot' = key[c]
               /\ ttries' = [ttries EXCEPT ![c] = ttries[c] + 1]
               /\ UNCHANGED <<tdata, task, pc, gate>>
          ELSE (* "index busy; retry": the task ends with no put. *)
               /\ task' = [task EXCEPT ![c] = "none"]
               /\ pc' = [pc EXCEPT ![c] = IF pc[c] = "wait" THEN "idle" ELSE pc[c]]
               /\ gate' = IF gate = c THEN Free ELSE gate
               /\ UNCHANGED <<slot, tdata, ttries>>
    /\ UNCHANGED <<head, moves, memo, key, txn, result, tries>>

(* detect, then the memo put inside the task. It runs also when the call *)
(* is gone. Last write wins.                                             *)
TaskRun(c) ==
    /\ task[c] = "run"
    /\ memo' = [k |-> IF KeyAtWrite THEN head ELSE key[c], v |-> tdata[c]]
    /\ task' = [task EXCEPT ![c] = "none"]
    /\ IF pc[c] = "wait"
          THEN /\ result' = [result EXCEPT ![c] = tdata[c]]
               /\ pc' = [pc EXCEPT ![c] = "done"]
          ELSE UNCHANGED <<result, pc>>
    /\ gate' = IF gate = c THEN Free ELSE gate
    /\ UNCHANGED <<head, slot, moves, key, txn, tdata, fixed>>

Finish(c) ==
    /\ pc[c] = "done"
    /\ pc' = [pc EXCEPT ![c] = "idle"]
    /\ UNCHANGED <<head, slot, moves, memo, key, txn, task, tdata, result, gate, fixed>>

(* tokio::time::timeout drops the call future. A guard that the call     *)
(* still holds (no task yet) drops with it. A lookup is instant, so the  *)
(* deadline ends it only while it waits for a busy gate.                 *)
Waiting(c) == pc[c] = "lookup" /\ memo.k # key[c] /\ SingleFlight /\ gate # Free

Deadline(c) ==
    /\ (pc[c] = "load" /\ LoadTimeout) \/ pc[c] = "wait" \/ Waiting(c)
    /\ pc' = [pc EXCEPT ![c] = "idle"]
    /\ gate' = IF gate = c /\ task[c] = "none" THEN Free ELSE gate
    /\ UNCHANGED <<head, slot, moves, memo, key, txn, task, tdata, result, fixed>>

(* A source commit and its hook: the view moves to the next graph commit. *)
Commit ==
    /\ head < MaxRev
    /\ head' = head + 1
    /\ UNCHANGED <<slot, moves, memo, pc, key, txn, task, tdata, result, gate, fixed>>

(* Another giraph mcp or giraph q process on the same slot. *)
OtherMove ==
    /\ moves < MaxMoves
    /\ slot' \in Revs \ {slot}
    /\ moves' = moves + 1
    /\ UNCHANGED <<head, memo, pc, key, txn, task, tdata, result, gate, fixed>>

Step(c) == View(c) \/ Advance(c) \/ Open(c) \/ Hit(c) \/ Miss(c) \/ Load(c)
           \/ TaskLoad(c) \/ TaskRun(c) \/ Finish(c)

Next == \/ \E c \in Calls : Step(c) \/ Deadline(c)
        \/ Commit \/ OtherMove

(* Clients call again, and the runtime runs each ready step. The deadline, *)
(* the commit, and the other process get no fairness.                      *)
Fair == \A c \in Calls :
            /\ WF_vars(View(c)) /\ WF_vars(Advance(c)) /\ WF_vars(Open(c))
            /\ WF_vars(Hit(c)) /\ WF_vars(Miss(c)) /\ WF_vars(Load(c))
            /\ WF_vars(TaskLoad(c)) /\ WF_vars(TaskRun(c)) /\ WF_vars(Finish(c))

Spec == Init /\ [][Next]_vars /\ Fair

-----------------------------------------------------------------------------
(* Safety *)

(* The Communities stored under key k come from the data of k. *)
MemoSound == memo.k # NoRev => memo.v = memo.k

(* "Slot moved by another request": a call answers from its own view. *)
ResultSound == \A c \in Calls : pc[c] = "done" => result[c] = key[c]

TxnSound == \A c \in Calls :
                pc[c] \in {"lookup", "load", "wait", "done"} => txn[c] = key[c]

(* At most one detect per graph commit at a time. *)
NoDuplicateCompute ==
    \A r \in Revs : Cardinality({c \in Calls : task[c] # "none" /\ key[c] = r}) <= 1

(* The memo key never goes back to an older graph commit. *)
NoStaleEviction ==
    [][memo.k # NoRev /\ memo'.k # memo.k => memo'.k > memo.k]_memo

(* Liveness: after the last commit, repeated calls fill the memo for good. *)
MemoFills == <>[](memo.k = head)
=============================================================================
