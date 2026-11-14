------------------------------- MODULE tree -------------------------------
(***************************************************************************)
(* add-windows-target, design review of D2 and D6: the worker tree as a   *)
(* Job Object. WorkerTree::spawn: create the job (kill-on-close), spawn    *)
(* the leader suspended, assign it, resume it. The leader can start one    *)
(* descendant (git, or a cycle child of the daemon), which inherits the    *)
(* job membership of the leader at its creation. The supervisor can die    *)
(* at every step (Crash). Hook flow (Daemon = FALSE): `run` ends with      *)
(* TerminateJobObject, then the supervisor exits. Detach flow (Daemon =    *)
(* TRUE): ready, release() = clear kill-on-close then close the handle,    *)
(* then `watch -d` exits; a start timeout ends the tree.                   *)
(* Mutant switches: Suspended = FALSE (assign after a plain spawn),        *)
(* InheritJob = TRUE (members hold a copy of the job handle), KillOnClose  *)
(* = FALSE, ReleaseClears = FALSE (release closes without the clear).      *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS Suspended, InheritJob, KillOnClose, ReleaseClears, Daemon

VARIABLES
    sp,      \* supervisor step
    salive,  \* the supervisor process exists
    sh,      \* the supervisor holds the job handle
    klim,    \* the job has the kill-on-close limit
    ls,      \* leader: "none", "susp", "run", "dead"
    lj,      \* the leader is in the job
    ds,      \* descendant: "none", "run", "dead"
    dj,      \* the descendant is in the job
    rk       \* history: the job killed the daemon after release() started

vars == <<sp, salive, sh, klim, ls, lj, ds, dj, rk>>

Steps == {"start", "job", "spawned", "assigned", "running", "ready",
          "cleared", "released", "ended", "exited"}

TypeOK ==
    /\ sp \in Steps /\ {salive, sh, klim, lj, dj, rk} \subseteq BOOLEAN
    /\ ls \in {"none", "susp", "run", "dead"} /\ ds \in {"none", "run", "dead"}

Init ==
    /\ sp = "start" /\ salive = TRUE /\ sh = FALSE /\ klim = FALSE
    /\ ls = "none" /\ lj = FALSE /\ ds = "none" /\ dj = FALSE /\ rk = FALSE

LiveL == ls \in {"susp", "run"}
\* With InheritJob a live member holds a copy of the job handle.
MemberHolds == InheritJob /\ (LiveL \/ ds = "run")
AfterRelease == sp \in {"cleared", "released", "exited"}

\* The kernel ends every member of the job (TerminateJobObject, kill-on-close).
KillJob ==
    /\ ls' = IF lj /\ LiveL THEN "dead" ELSE ls
    /\ ds' = IF dj /\ ds = "run" THEN "dead" ELSE ds
    /\ rk' = (rk \/ (lj /\ ls = "run" /\ AfterRelease))

\* The handle of the supervisor closes (CloseHandle, exit, or death). The
\* close of the last handle kills the members when the limit is set.
CloseSup ==
    /\ sh' = FALSE
    /\ IF sh /\ klim /\ ~MemberHolds THEN KillJob ELSE UNCHANGED <<ls, ds, rk>>

(* WorkerTree::spawn, D2 steps 1 to 4 *)
CreateJob == salive /\ sp = "start" /\ sp' = "job" /\ sh' = TRUE /\ klim' = KillOnClose
    /\ UNCHANGED <<salive, ls, lj, ds, dj, rk>>
Spawn == salive /\ sp = "job" /\ sp' = "spawned"
    /\ ls' = (IF Suspended THEN "susp" ELSE "run")
    /\ UNCHANGED <<salive, sh, klim, lj, ds, dj, rk>>
Assign == salive /\ sp = "spawned" /\ sp' = "assigned" /\ lj' = LiveL
    /\ UNCHANGED <<salive, sh, klim, ls, ds, dj, rk>>
Resume == salive /\ sp = "assigned" /\ sp' = "running"
    /\ ls' = (IF ls = "susp" THEN "run" ELSE ls)
    /\ UNCHANGED <<salive, sh, klim, lj, ds, dj, rk>>

(* The tree *)
LSpawn == ls = "run" /\ ds = "none" /\ ds' = "run" /\ dj' = lj
    /\ UNCHANGED <<sp, salive, sh, klim, ls, lj, rk>>
LExit == ls = "run" /\ ls' = "dead" /\ UNCHANGED <<sp, salive, sh, klim, lj, ds, dj, rk>>
DExit == ds = "run" /\ ds' = "dead" /\ UNCHANGED <<sp, salive, sh, klim, ls, lj, dj, rk>>

(* Hook flow *)
Terminate == salive /\ ~Daemon /\ sp = "running" /\ sp' = "ended" /\ KillJob
    /\ UNCHANGED <<salive, sh, klim, lj, dj>>
SupExit == salive /\ sp = "ended" /\ sp' = "exited" /\ salive' = FALSE /\ CloseSup
    /\ UNCHANGED <<klim, lj, dj>>

(* Detach flow, D6 *)
Ready == salive /\ Daemon /\ sp = "running" /\ ls = "run" /\ sp' = "ready"
    /\ UNCHANGED <<salive, sh, klim, ls, lj, ds, dj, rk>>
StartTimeout == salive /\ Daemon /\ sp = "running" /\ sp' = "ended" /\ KillJob
    /\ UNCHANGED <<salive, sh, klim, lj, dj>>
Clear == salive /\ sp = "ready" /\ sp' = "cleared" /\ klim' = (klim /\ ~ReleaseClears)
    /\ UNCHANGED <<salive, sh, ls, lj, ds, dj, rk>>
Release == salive /\ sp = "cleared" /\ sp' = "released" /\ CloseSup
    /\ UNCHANGED <<salive, klim, lj, dj>>
DetachExit == salive /\ sp = "released" /\ sp' = "exited" /\ salive' = FALSE
    /\ UNCHANGED <<sh, klim, ls, lj, ds, dj, rk>>

\* The supervisor dies at any step (TerminateProcess from outside).
Crash == salive /\ sp # "exited" /\ salive' = FALSE /\ CloseSup
    /\ UNCHANGED <<sp, klim, lj, dj>>

Next == CreateJob \/ Spawn \/ Assign \/ Resume \/ LSpawn \/ LExit \/ DExit
     \/ Terminate \/ SupExit \/ Ready \/ StartTimeout \/ Clear \/ Release
     \/ DetachExit \/ Crash

Spec == Init /\ [][Next]_vars

\* Hook flow: once the supervisor is gone, no member of its tree runs.
NoOrphan == (~Daemon /\ ~salive) => (ls # "run" /\ ds # "run")
\* After the spawn, every live member is in the job.
AllInJob == sp \in {"running", "ready", "cleared", "released", "ended", "exited"}
            => ((LiveL => lj) /\ (ds = "run" => dj))
\* Detach: the job never kills the daemon after release() started.
DaemonKept == ~rk
\* Residual gap: a death between the spawn and the assign leaves a suspended
\* leader outside the job (it never runs, but it holds its inherited handles).
NoSuspendedLeak == ~salive => ls # "susp"
=============================================================================
