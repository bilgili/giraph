------------------------------- MODULE stop -------------------------------
(***************************************************************************)
(* add-windows-target, design review of D5: the stop channel as a named    *)
(* pipe with a predictable name (blake3 of the state directory path).      *)
(* The pipe namespace is global: any local user can create a name that     *)
(* does not exist (Squatter). The watcher creates the first instance with  *)
(* FILE_FLAG_FIRST_PIPE_INSTANCE. A same-user client can connect and hold  *)
(* its instance (the daemon reads one line with a 1 s timeout). The probe  *)
(* of the MCP server opens the name; on ERROR_PIPE_BUSY it waits 100 ms    *)
(* (WaitNamedPipeW), and a wait with no free instance is NotLive.          *)
(* ListenFirst = TRUE: the daemon creates its next instance before it      *)
(* serves the connected one, so one instance always listens. FALSE: it     *)
(* creates the next instance after the served one closes.                  *)
(* SidCheck = TRUE: the client checks the user of the server.              *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS Squatter, SidCheck, ListenFirst

VARIABLES
    wd,     \* watcher: "off", "live", "gone" (failed start or stopped)
    owner,  \* creator of the instances of the name: "none", "daemon", "other"
    nl,     \* listening instances of the daemon
    nb,     \* daemon instances that a connected client holds
    pw,     \* the probe waits in WaitNamedPipeW
    fpos,   \* history: a probe answered Live with no live watcher behind it
    fneg    \* history: a probe answered NotLive while the watcher was live

vars == <<wd, owner, nl, nb, pw, fpos, fneg>>

TypeOK ==
    /\ wd \in {"off", "live", "gone"} /\ owner \in {"none", "daemon", "other"}
    /\ nl \in 0..1 /\ nb \in 0..1 /\ {pw, fpos, fneg} \subseteq BOOLEAN

Init == wd = "off" /\ owner = "none" /\ nl = 0 /\ nb = 0
        /\ pw = FALSE /\ fpos = FALSE /\ fneg = FALSE

Real == wd = "live" /\ owner = "daemon"

\* The watcher holds watch.lock and creates the first instance.
Start ==
    /\ wd = "off"
    /\ IF owner = "none"
       THEN wd' = "live" /\ owner' = "daemon" /\ nl' = 1
       ELSE wd' = "gone" /\ UNCHANGED <<owner, nl>>
    /\ UNCHANGED <<nb, pw, fpos, fneg>>

\* A process of another user creates the name while no instance exists.
Squat == Squatter /\ owner = "none" /\ owner' = "other"
    /\ UNCHANGED <<wd, nl, nb, pw, fpos, fneg>>

\* A same-user client connects and holds its instance.
Hold == wd = "live" /\ owner = "daemon" /\ nl = 1 /\ nb = 0 /\ nb' = 1
    /\ nl' = (IF ListenFirst THEN 1 ELSE 0)
    /\ UNCHANGED <<wd, owner, pw, fpos, fneg>>

\* The held instance closes. With no other instance the name lapses.
Free == nb = 1 /\ nb' = 0
    /\ owner' = (IF nl = 0 /\ owner = "daemon" THEN "none" ELSE owner)
    /\ UNCHANGED <<wd, nl, pw, fpos, fneg>>

\* The daemon creates its next instance (after a lapse, only if free).
NewInst == wd = "live" /\ nl = 0 /\ nb = 0 /\ owner = "none"
    /\ owner' = "daemon" /\ nl' = 1
    /\ UNCHANGED <<wd, nb, pw, fpos, fneg>>

Stop == wd = "live" /\ wd' = "gone" /\ nl' = 0 /\ nb' = 0
    /\ owner' = (IF owner = "daemon" THEN "none" ELSE owner)
    /\ UNCHANGED <<pw, fpos, fneg>>

\* The probe opens the name (CreateFileW).
Probe ==
    /\ pw = FALSE
    /\ CASE owner = "none"   -> (fneg' = (fneg \/ wd = "live") /\ UNCHANGED <<pw, fpos>>)
         [] owner = "other"  -> (fpos' = (fpos \/ ~SidCheck) /\ UNCHANGED <<pw, fneg>>)
         [] nl = 1           -> (fpos' = (fpos \/ ~Real) /\ UNCHANGED <<pw, fneg>>)
         [] OTHER            -> (pw' = TRUE /\ UNCHANGED <<fpos, fneg>>)
    /\ UNCHANGED <<wd, owner, nl, nb>>

\* WaitNamedPipeW ends: a free instance, or the 100 ms pass (NotLive).
WaitEnd ==
    /\ pw = TRUE /\ pw' = FALSE
    /\ CASE owner = "daemon" /\ nl = 1 -> UNCHANGED <<fpos, fneg>>
         [] owner = "other"            -> (fpos' = (fpos \/ ~SidCheck) /\ UNCHANGED fneg)
         [] OTHER                      -> (fneg' = (fneg \/ wd = "live") /\ UNCHANGED fpos)
    /\ UNCHANGED <<wd, owner, nl, nb>>

Next == Start \/ Squat \/ Hold \/ Free \/ NewInst \/ Stop \/ Probe \/ WaitEnd
Spec == Init /\ [][Next]_vars

\* A Live answer proves a live watcher of this user.
NoFalseLive == ~fpos
\* A live watcher is never reported as absent.
NoFalseNotLive == ~fneg
\* While the watcher runs, no other user serves its stop channel.
StopChannelKept == wd = "live" => owner # "other"
=============================================================================
