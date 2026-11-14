------------------------------- MODULE stop -------------------------------
(***************************************************************************)
(* add-windows-target, design review of D5: the stop channel as a named    *)
(* pipe with a predictable name (blake3 of the state directory path).      *)
(* The pipe namespace is global: any local user can create a name that     *)
(* does not exist (Squatter). A watcher takes watch.lock, then creates the *)
(* first instance with FILE_FLAG_FIRST_PIPE_INSTANCE. A same-user client   *)
(* can connect and hold its instance (the daemon reads one line with a     *)
(* 1 s timeout); a held instance keeps the name after the server closes.   *)
(* The probe of the MCP server opens the name; on ERROR_PIPE_BUSY it waits *)
(* 100 ms (WaitNamedPipeW), and a wait with no free instance is NotLive.   *)
(* Two watchers run one after the other on one state directory (W).       *)
(* ListenFirst = TRUE: the daemon creates its next instance before it      *)
(* serves the connected one, so one instance always listens. FALSE: it     *)
(* creates the next instance after the served one closes.                  *)
(* SidCheck = TRUE: the client checks the user of the server.              *)
(* CloseFirst = TRUE: a watcher closes its stop channel before it releases *)
(* watch.lock (pre-merge review M3). FALSE: it releases the lock first.    *)
(* BindRetry = TRUE: a bind that finds the instances of an exiting watcher *)
(* waits until they go (2 s in the code). FALSE: the start fails at once.  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS Squatter, SidCheck, ListenFirst, CloseFirst, BindRetry

W == {"w1", "w2"}

VARIABLES
    pc,      \* per watcher: "off", "locked" (holds watch.lock, before bind),
             \* "live" (past bind, before close), "closed" (channel closed,
             \* lock held), "unlocked" (lock released, channel open), "gone"
    holder,  \* the holder of watch.lock: a watcher or "none"
    owner,   \* creator of the instances of the name: "none", "other", or a watcher
    nl,      \* listening instances of the owner
    nb,      \* instances of the owner that a connected client holds
    pw,      \* the probe waits in WaitNamedPipeW
    fpos,    \* history: a probe answered Live with no live lock holder behind it
    fneg,    \* history: a probe answered NotLive while a watcher was live
    refused  \* history: a start failed on the instances of an exiting watcher

vars == <<pc, holder, owner, nl, nb, pw, fpos, fneg, refused>>

TypeOK ==
    /\ pc \in [W -> {"off", "locked", "live", "closed", "unlocked", "gone"}]
    /\ holder \in W \cup {"none"} /\ owner \in W \cup {"none", "other"}
    /\ nl \in 0..1 /\ nb \in 0..1 /\ {pw, fpos, fneg, refused} \subseteq BOOLEAN

Init == pc = [w \in W |-> "off"] /\ holder = "none" /\ owner = "none"
        /\ nl = 0 /\ nb = 0
        /\ pw = FALSE /\ fpos = FALSE /\ fneg = FALSE /\ refused = FALSE

AnyLive == \E w \in W : pc[w] = "live"
\* The owner of the listening instance is a live watcher that holds the lock.
Real == owner \in W /\ pc[owner] = "live" /\ holder = owner

\* The watcher takes watch.lock.
Lock(w) == pc[w] = "off" /\ holder = "none"
    /\ holder' = w /\ pc' = [pc EXCEPT ![w] = "locked"]
    /\ UNCHANGED <<owner, nl, nb, pw, fpos, fneg, refused>>

\* The lock holder creates the first instance. With BindRetry, a name that
\* an exiting watcher still holds makes the bind wait (no step).
Bind(w) == pc[w] = "locked" /\ owner = "none"
    /\ pc' = [pc EXCEPT ![w] = "live"] /\ owner' = w /\ nl' = 1
    /\ UNCHANGED <<holder, nb, pw, fpos, fneg, refused>>

\* The first instance fails: the start fails and the lock goes.
Refuse(w) == pc[w] = "locked" /\ owner # "none"
    /\ (owner = "other" \/ ~BindRetry)
    /\ pc' = [pc EXCEPT ![w] = "gone"] /\ holder' = "none"
    /\ refused' = (refused \/ owner \in W)
    /\ UNCHANGED <<owner, nl, nb, pw, fpos, fneg>>

\* A process of another user creates the name while no instance exists.
Squat == Squatter /\ owner = "none" /\ owner' = "other"
    /\ UNCHANGED <<pc, holder, nl, nb, pw, fpos, fneg, refused>>

\* A same-user client connects and holds its instance.
Hold == owner \in W /\ nl = 1 /\ nb = 0 /\ nb' = 1
    /\ nl' = (IF ListenFirst THEN 1 ELSE 0)
    /\ UNCHANGED <<pc, holder, owner, pw, fpos, fneg, refused>>

\* The held instance closes. With no other instance the name lapses.
Free == nb = 1 /\ nb' = 0
    /\ owner' = (IF nl = 0 /\ owner \in W THEN "none" ELSE owner)
    /\ UNCHANGED <<pc, holder, nl, pw, fpos, fneg, refused>>

\* The live daemon creates its next instance (after a lapse, only if free).
NewInst(w) == pc[w] = "live" /\ nl = 0 /\ nb = 0 /\ owner = "none"
    /\ owner' = w /\ nl' = 1
    /\ UNCHANGED <<pc, holder, nb, pw, fpos, fneg, refused>>

\* The watcher closes its stop channel (the drop of StopServer): the
\* listening instance goes; a held instance keeps the name until Free.
Close(w) ==
    /\ \/ CloseFirst /\ pc[w] = "live" /\ pc' = [pc EXCEPT ![w] = "closed"]
       \/ ~CloseFirst /\ pc[w] = "unlocked" /\ pc' = [pc EXCEPT ![w] = "gone"]
    /\ nl' = (IF owner = w THEN 0 ELSE nl)
    /\ owner' = (IF owner = w /\ nb = 0 THEN "none" ELSE owner)
    /\ UNCHANGED <<holder, nb, pw, fpos, fneg, refused>>

\* The watcher releases watch.lock (the drop of the lock file).
Unlock(w) ==
    /\ \/ CloseFirst /\ pc[w] = "closed" /\ pc' = [pc EXCEPT ![w] = "gone"]
       \/ ~CloseFirst /\ pc[w] = "live" /\ pc' = [pc EXCEPT ![w] = "unlocked"]
    /\ holder' = "none"
    /\ UNCHANGED <<owner, nl, nb, pw, fpos, fneg, refused>>

\* The probe opens the name (CreateFileW).
Probe ==
    /\ pw = FALSE
    /\ CASE owner = "none"   -> (fneg' = (fneg \/ AnyLive) /\ UNCHANGED <<pw, fpos>>)
         [] owner = "other"  -> (fpos' = (fpos \/ ~SidCheck) /\ UNCHANGED <<pw, fneg>>)
         [] nl = 1           -> (fpos' = (fpos \/ ~Real) /\ UNCHANGED <<pw, fneg>>)
         [] OTHER            -> (pw' = TRUE /\ UNCHANGED <<fpos, fneg>>)
    /\ UNCHANGED <<pc, holder, owner, nl, nb, refused>>

\* WaitNamedPipeW ends: a free instance, or the 100 ms pass (NotLive).
WaitEnd ==
    /\ pw = TRUE /\ pw' = FALSE
    /\ CASE owner \in W /\ nl = 1 -> (fpos' = (fpos \/ ~Real) /\ UNCHANGED fneg)
         [] owner = "other"       -> (fpos' = (fpos \/ ~SidCheck) /\ UNCHANGED fneg)
         [] OTHER                 -> (fneg' = (fneg \/ AnyLive) /\ UNCHANGED fpos)
    /\ UNCHANGED <<pc, holder, owner, nl, nb, refused>>

Next == \/ Squat \/ Hold \/ Free \/ Probe \/ WaitEnd
        \/ \E w \in W : Lock(w) \/ Bind(w) \/ Refuse(w) \/ NewInst(w) \/ Close(w) \/ Unlock(w)
Spec == Init /\ [][Next]_vars

\* A Live answer proves a live watcher of this user that holds watch.lock.
NoFalseLive == ~fpos
\* A live watcher is never reported as absent.
NoFalseNotLive == ~fneg
\* While a watcher runs, no other user serves its stop channel.
StopChannelKept == \A w \in W : pc[w] = "live" => owner # "other"
\* A probe can reach a listening instance only while its watcher holds the
\* lock and is past bind and before close (pre-merge review M3).
ChannelInsideLock == (owner \in W /\ nl = 1) => Real
\* A start fails only on a squatter, not on a watcher that exits.
NoSpuriousRefusal == ~refused
=============================================================================
