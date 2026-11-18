---------------------------- MODULE design ----------------------------
(* mcp-serve-without-graph D2: a tool call is a caller (the rmcp request   *)
(* future, which a deadline or cancel drops) and a detached open task      *)
(* (tokio::spawn of get_or_try_init), which an abort does NOT drop. The    *)
(* task of an aborted caller (an orphan) keeps the lock and finishes the   *)
(* open. An orphan that is still queued on the semaphore later takes the   *)
(* lock and may run an open of its own. design.cfg checks safety with 3    *)
(* calls and 5 tasks; design-live.cfg checks LaterCallsRun with 2 and 4.   *)
EXTENDS Naturals, FiniteSets

CONSTANTS Calls, Tasks, MaxFails, MaxAborts, None

VARIABLES state, marker, cpc, ans, mytask, tpc, tres, lock,
          live, installed, failsLeft, abortsLeft

vars == <<state, marker, cpc, ans, mytask, tpc, tres, lock, live, installed, failsLeft, abortsLeft>>

CPhases == {"idle", "arrived", "waiting", "running", "answered"}
TPhases == {"free", "queued", "checking", "opening", "connected", "done"}

TypeOK ==
  /\ state \in {"Closed", "Open"}
  /\ marker \in BOOLEAN
  /\ cpc \in [Calls -> CPhases]
  /\ ans \in [Calls -> {"none", "ok", "err", "aborted"}]
  /\ mytask \in [Calls -> Tasks \cup {None}]
  /\ tpc \in [Tasks -> TPhases]
  /\ tres \in [Tasks -> {"none", "ok", "err"}]
  /\ lock \in Tasks \cup {None}
  /\ live \in Nat /\ installed \in Nat
  /\ failsLeft \in 0..MaxFails /\ abortsLeft \in 0..MaxAborts

Init ==
  /\ state = "Closed" /\ marker = FALSE
  /\ cpc = [c \in Calls |-> "idle"] /\ ans = [c \in Calls |-> "none"]
  /\ mytask = [c \in Calls |-> None]
  /\ tpc = [t \in Tasks |-> "free"] /\ tres = [t \in Tasks |-> "none"]
  /\ lock = None /\ live = 0 /\ installed = 0
  /\ failsLeft = MaxFails /\ abortsLeft = MaxAborts

Owned(t) == \E c \in Calls : mytask[c] = t

CreateMarker == ~marker /\ marker' = TRUE
  /\ UNCHANGED <<state, cpc, ans, mytask, tpc, tres, lock, live, installed, failsLeft, abortsLeft>>

Arrive(c) == cpc[c] = "idle" /\ cpc' = [cpc EXCEPT ![c] = "arrived"] /\ ans' = [ans EXCEPT ![c] = "none"]
  /\ UNCHANGED <<state, marker, mytask, tpc, tres, lock, live, installed, failsLeft, abortsLeft>>

(* Session::call: get() fast path, else spawn a detached task. *)
DispatchOpen(c) == cpc[c] = "arrived" /\ state = "Open"
  /\ cpc' = [cpc EXCEPT ![c] = "running"]
  /\ UNCHANGED <<state, marker, ans, mytask, tpc, tres, lock, live, installed, failsLeft, abortsLeft>>
DispatchClosed(c) == cpc[c] = "arrived" /\ state = "Closed"
  /\ (\E t \in Tasks : tpc[t] = "free"
       /\ tpc' = [tpc EXCEPT ![t] = "queued"]
       /\ tres' = [tres EXCEPT ![t] = "none"]
       /\ mytask' = [mytask EXCEPT ![c] = t])
  /\ cpc' = [cpc EXCEPT ![c] = "waiting"]
  /\ UNCHANGED <<state, marker, ans, lock, live, installed, failsLeft, abortsLeft>>

(* get_or_try_init: initialized() check, then the semaphore, then re-check. *)
TFast(t) == tpc[t] = "queued" /\ state = "Open"
  /\ tpc' = [tpc EXCEPT ![t] = "done"] /\ tres' = [tres EXCEPT ![t] = "ok"]
  /\ UNCHANGED <<state, marker, cpc, ans, mytask, lock, live, installed, failsLeft, abortsLeft>>
TAcquire(t) == tpc[t] = "queued" /\ lock = None
  /\ (IF state = "Open"
       THEN /\ tpc' = [tpc EXCEPT ![t] = "done"] /\ tres' = [tres EXCEPT ![t] = "ok"] /\ lock' = None
       ELSE /\ tpc' = [tpc EXCEPT ![t] = "checking"] /\ lock' = t /\ UNCHANGED tres)
  /\ UNCHANGED <<state, marker, cpc, ans, mytask, live, installed, failsLeft, abortsLeft>>
TCheck(t) == tpc[t] = "checking" /\ lock = t
  /\ (IF marker
       THEN /\ tpc' = [tpc EXCEPT ![t] = "opening"] /\ UNCHANGED <<tres, lock>>
       ELSE /\ tpc' = [tpc EXCEPT ![t] = "done"] /\ tres' = [tres EXCEPT ![t] = "err"] /\ lock' = None)
  /\ UNCHANGED <<state, marker, cpc, ans, mytask, live, installed, failsLeft, abortsLeft>>
TFail(t) == tpc[t] = "opening" /\ lock = t /\ failsLeft > 0
  /\ failsLeft' = failsLeft - 1
  /\ tpc' = [tpc EXCEPT ![t] = "done"] /\ tres' = [tres EXCEPT ![t] = "err"] /\ lock' = None
  /\ UNCHANGED <<state, marker, cpc, ans, mytask, live, installed, abortsLeft>>
TConnect(t) == tpc[t] = "opening" /\ lock = t
  /\ tpc' = [tpc EXCEPT ![t] = "connected"] /\ live' = live + 1
  /\ UNCHANGED <<state, marker, cpc, ans, mytask, tres, lock, installed, failsLeft, abortsLeft>>
TInstall(t) == tpc[t] = "connected" /\ lock = t
  /\ state' = "Open" /\ installed' = installed + 1
  /\ tpc' = [tpc EXCEPT ![t] = "done"] /\ tres' = [tres EXCEPT ![t] = "ok"] /\ lock' = None
  /\ UNCHANGED <<marker, cpc, ans, mytask, live, failsLeft, abortsLeft>>

(* The caller reads the JoinHandle. *)
Collect(c) == cpc[c] = "waiting" /\ mytask[c] # None /\ tpc[mytask[c]] = "done"
  /\ (LET t == mytask[c] IN
       /\ cpc' = [cpc EXCEPT ![c] = IF tres[t] = "ok" THEN "running" ELSE "answered"]
       /\ ans' = [ans EXCEPT ![c] = IF tres[t] = "ok" THEN "none" ELSE "err"]
       /\ tpc' = [tpc EXCEPT ![t] = "free"]
       /\ mytask' = [mytask EXCEPT ![c] = None])
  /\ UNCHANGED <<state, marker, tres, lock, live, installed, failsLeft, abortsLeft>>
Run(c) == cpc[c] = "running"
  /\ cpc' = [cpc EXCEPT ![c] = "answered"] /\ ans' = [ans EXCEPT ![c] = "ok"]
  /\ UNCHANGED <<state, marker, mytask, tpc, tres, lock, live, installed, failsLeft, abortsLeft>>

(* Deadline or cancel: drops only the caller; the task becomes an orphan. *)
Abort(c) == cpc[c] \in {"waiting", "running"} /\ abortsLeft > 0
  /\ abortsLeft' = abortsLeft - 1
  /\ cpc' = [cpc EXCEPT ![c] = "answered"] /\ ans' = [ans EXCEPT ![c] = "aborted"]
  /\ mytask' = [mytask EXCEPT ![c] = None]
  /\ UNCHANGED <<state, marker, tpc, tres, lock, live, installed, failsLeft>>
(* An orphan that finished: its JoinHandle was dropped, the task ends. *)
Reap(t) == tpc[t] = "done" /\ ~Owned(t)
  /\ tpc' = [tpc EXCEPT ![t] = "free"]
  /\ UNCHANGED <<state, marker, cpc, ans, mytask, tres, lock, live, installed, failsLeft, abortsLeft>>
Reissue(c) == cpc[c] = "answered" /\ cpc' = [cpc EXCEPT ![c] = "idle"]
  /\ UNCHANGED <<state, marker, ans, mytask, tpc, tres, lock, live, installed, failsLeft, abortsLeft>>

Next ==
  \/ CreateMarker
  \/ \E c \in Calls : Arrive(c) \/ DispatchOpen(c) \/ DispatchClosed(c) \/ Collect(c) \/ Run(c) \/ Abort(c) \/ Reissue(c)
  \/ \E t \in Tasks : TFast(t) \/ TAcquire(t) \/ TCheck(t) \/ TFail(t) \/ TConnect(t) \/ TInstall(t) \/ Reap(t)

Fairness ==
  /\ \A c \in Calls : WF_vars(DispatchOpen(c)) /\ WF_vars(DispatchClosed(c)) /\ WF_vars(Collect(c)) /\ WF_vars(Run(c))
  /\ \A t \in Tasks : WF_vars(TFast(t)) /\ SF_vars(TAcquire(t)) /\ WF_vars(TCheck(t))
                      /\ WF_vars(TConnect(t)) /\ WF_vars(TInstall(t)) /\ WF_vars(Reap(t))

Spec == Init /\ [][Next]_vars /\ Fairness

AtMostOneStore == live <= 1
OpenOnce       == installed <= 1
NoToolInClosed == \A c \in Calls : cpc[c] = "running" => state = "Open"
NoMarkerNoOpen == ~marker => (state = "Closed" /\ \A c \in Calls : ans[c] \in {"none", "err", "aborted"})
(* The code-only state: a lock holder that no live call waits for. *)
NoOrphanHoldsLock == lock # None => Owned(lock)
NeverBackToClosed == [][state = "Open" => state' = "Open"]_vars
LaterCallsRun ==
  \A c \in Calls :
    (cpc[c] = "arrived" /\ marker /\ failsLeft = 0 /\ abortsLeft = 0)
      ~> (cpc[c] = "answered" /\ ans[c] = "ok")
=============================================================================
