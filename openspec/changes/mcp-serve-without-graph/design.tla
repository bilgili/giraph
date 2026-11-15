---------------------------- MODULE design ----------------------------
(***************************************************************************)
(* mcp-serve-without-graph, design D1 and D2: the server state Closed or   *)
(* Open, the graph-repository marker that an outside process (giraph init) *)
(* can create at any step, and concurrent tool calls (rmcp runs each       *)
(* request as its own task).                                               *)
(*                                                                         *)
(* A tool call:                                                            *)
(*   idle -> arrived -> (state Open)   running -> answered "ok"            *)
(*                   -> (state Closed) wait -> [lock] -> checking          *)
(*   checking: no marker -> answered "noRepo"                              *)
(*             marker    -> opening -> connected -> install -> running     *)
(*   opening:  the open can fail -> answered "openFailed" (state Closed)   *)
(*   Abort: the deadline or a cancel drops the call future in any phase;   *)
(*          a connected store that is not installed is dropped with it.    *)
(*                                                                         *)
(* RECHECK = FALSE is the weakest reading of D2: step 1 reads the state    *)
(* without the lock, and the lock covers only "the check and the open".    *)
(* RECHECK = TRUE re-reads the state after the lock is taken (double-      *)
(* checked; tokio OnceCell::get_or_try_init behaves so).                   *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS Calls,      \* concurrent request tasks
          MaxFails,   \* opens that may fail (half-built repository, store error)
          MaxAborts,  \* deadlines or cancels
          RECHECK,    \* see the header
          None

VARIABLES state,      \* "Closed" | "Open"
          marker,     \* giraph.graphRepo key and graph marker exist
          pc,         \* phase of each call
          ans,        \* answer of each call
          lock,       \* holder of the open lock, or None
          live,       \* index stores that are open now
          installed,  \* moves to Open (servers installed)
          failsLeft,
          abortsLeft

vars == <<state, marker, pc, ans, lock, live, installed, failsLeft, abortsLeft>>

Phases  == {"idle", "arrived", "wait", "checking", "opening", "connected", "running", "answered"}
Answers == {"none", "ok", "noRepo", "openFailed", "aborted"}

TypeOK ==
  /\ state \in {"Closed", "Open"}
  /\ marker \in BOOLEAN
  /\ pc \in [Calls -> Phases]
  /\ ans \in [Calls -> Answers]
  /\ lock \in Calls \cup {None}
  /\ live \in Nat /\ installed \in Nat
  /\ failsLeft \in 0..MaxFails /\ abortsLeft \in 0..MaxAborts

Init ==
  /\ state = "Closed"          \* start in a directory with no graph repository
  /\ marker = FALSE
  /\ pc = [c \in Calls |-> "idle"]
  /\ ans = [c \in Calls |-> "none"]
  /\ lock = None
  /\ live = 0 /\ installed = 0
  /\ failsLeft = MaxFails /\ abortsLeft = MaxAborts

Holds(c) == lock = c
Release(c) == lock' = IF lock = c THEN None ELSE lock

(* Environment: `giraph init` writes the key and the marker. *)
CreateMarker ==
  /\ ~marker
  /\ marker' = TRUE
  /\ UNCHANGED <<state, pc, ans, lock, live, installed, failsLeft, abortsLeft>>

(* A client sends a tool call on a free request slot. *)
Arrive(c) ==
  /\ pc[c] = "idle"
  /\ pc' = [pc EXCEPT ![c] = "arrived"]
  /\ ans' = [ans EXCEPT ![c] = "none"]
  /\ UNCHANGED <<state, marker, lock, live, installed, failsLeft, abortsLeft>>

(* D2 step 1: in Open the tool runs; in Closed the call goes to step 2. *)
Dispatch(c) ==
  /\ pc[c] = "arrived"
  /\ pc' = [pc EXCEPT ![c] = IF state = "Open" THEN "running" ELSE "wait"]
  /\ UNCHANGED <<state, marker, ans, lock, live, installed, failsLeft, abortsLeft>>

(* D2 step 2: take the lock. With RECHECK, a call that finds Open releases *)
(* the lock at once and runs the tool.                                     *)
Acquire(c) ==
  /\ pc[c] = "wait"
  /\ lock = None
  /\ IF RECHECK /\ state = "Open"
       THEN /\ pc' = [pc EXCEPT ![c] = "running"]
            /\ lock' = None
       ELSE /\ pc' = [pc EXCEPT ![c] = "checking"]
            /\ lock' = c
  /\ UNCHANGED <<state, marker, ans, live, installed, failsLeft, abortsLeft>>

(* marker::open(cwd) under the lock. *)
Check(c) ==
  /\ pc[c] = "checking" /\ Holds(c)
  /\ IF marker
       THEN /\ pc' = [pc EXCEPT ![c] = "opening"]
            /\ UNCHANGED <<ans, lock>>
       ELSE /\ pc' = [pc EXCEPT ![c] = "answered"]
            /\ ans' = [ans EXCEPT ![c] = "noRepo"]
            /\ lock' = None
  /\ UNCHANGED <<state, marker, live, installed, failsLeft, abortsLeft>>

(* Server::open_flags connects the store (live store, not yet installed). *)
Connect(c) ==
  /\ pc[c] = "opening" /\ Holds(c)
  /\ pc' = [pc EXCEPT ![c] = "connected"]
  /\ live' = live + 1
  /\ UNCHANGED <<state, marker, ans, lock, installed, failsLeft, abortsLeft>>

(* The open fails before a store is live: the state stays Closed (D2). *)
OpenFail(c) ==
  /\ pc[c] = "opening" /\ Holds(c)
  /\ failsLeft > 0
  /\ failsLeft' = failsLeft - 1
  /\ pc' = [pc EXCEPT ![c] = "answered"]
  /\ ans' = [ans EXCEPT ![c] = "openFailed"]
  /\ lock' = None
  /\ UNCHANGED <<state, marker, live, installed, abortsLeft>>

(* Move to Open. A second install (weakest reading) replaces the server;   *)
(* its store stays open, because tasks of other calls still hold it.       *)
Install(c) ==
  /\ pc[c] = "connected" /\ Holds(c)
  /\ state' = "Open"
  /\ installed' = installed + 1
  /\ pc' = [pc EXCEPT ![c] = "running"]
  /\ lock' = None
  /\ UNCHANGED <<marker, ans, live, failsLeft, abortsLeft>>

(* The tool runs on the installed server. *)
Run(c) ==
  /\ pc[c] = "running"
  /\ pc' = [pc EXCEPT ![c] = "answered"]
  /\ ans' = [ans EXCEPT ![c] = "ok"]
  /\ UNCHANGED <<state, marker, lock, live, installed, failsLeft, abortsLeft>>

(* Deadline or cancel: the call future drops, with its lock guard and its *)
(* store that is not installed.                                           *)
Abort(c) ==
  /\ pc[c] \in {"wait", "checking", "opening", "connected", "running"}
  /\ abortsLeft > 0
  /\ abortsLeft' = abortsLeft - 1
  /\ live' = IF pc[c] = "connected" THEN live - 1 ELSE live
  /\ pc' = [pc EXCEPT ![c] = "answered"]
  /\ ans' = [ans EXCEPT ![c] = "aborted"]
  /\ Release(c)
  /\ UNCHANGED <<state, marker, installed, failsLeft>>

(* The client sends a later call on the same slot. *)
Reissue(c) ==
  /\ pc[c] = "answered"
  /\ pc' = [pc EXCEPT ![c] = "idle"]
  /\ UNCHANGED <<state, marker, ans, lock, live, installed, failsLeft, abortsLeft>>

Next ==
  \/ CreateMarker
  \/ \E c \in Calls :
       \/ Arrive(c) \/ Dispatch(c) \/ Acquire(c) \/ Check(c) \/ Connect(c)
       \/ OpenFail(c) \/ Install(c) \/ Run(c) \/ Abort(c) \/ Reissue(c)

(* Fairness: the server's own steps progress. The client, the environment, *)
(* failures, and aborts get no fairness.                                   *)
Fairness ==
  \A c \in Calls :
    /\ WF_vars(Dispatch(c))
    /\ SF_vars(Acquire(c))
    /\ WF_vars(Check(c))
    /\ WF_vars(Connect(c))
    /\ WF_vars(Install(c))
    /\ WF_vars(Run(c))

Spec == Init /\ [][Next]_vars /\ Fairness

(* ---------------- safety ---------------- *)
AtMostOneStore == live <= 1
OpenOnce       == installed <= 1
NoToolInClosed == \A c \in Calls : pc[c] = "running" => state = "Open"
(* A call that answers while no marker ever existed gets the error text,   *)
(* never a result and never an open failure.                               *)
NoMarkerNoOpen == ~marker => \A c \in Calls : ans[c] \in {"none", "noRepo", "aborted"}
NeverBackToClosed == [][state = "Open" => state' = "Open"]_vars

(* ---------------- liveness ---------------- *)
(* Once the marker exists and no open can fail and no abort remains, every *)
(* call that then arrives runs the tool.                                   *)
LaterCallsRun ==
  \A c \in Calls :
    (pc[c] = "arrived" /\ marker /\ failsLeft = 0 /\ abortsLeft = 0)
      ~> (pc[c] = "answered" /\ ans[c] = "ok")

(* TLC bound for the weakest reading, whose counters can grow. *)
Bound == installed <= 3 /\ live <= 3
=============================================================================
