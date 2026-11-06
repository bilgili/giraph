------------------------------ MODULE supervise ------------------------------
(***************************************************************************)
(* Write handshake of the supervisor (design D10, revision 7, Codex       *)
(* round 4). One supervisor, one worker, two pipes.                        *)
(*  - phase pipe (worker -> supervisor): `w` request, `c` section end.    *)
(*  - grant pipe (supervisor -> worker): `g` grant or `n` refusal.        *)
(* The supervisor loop is: read bytes one at a time until the pipe is     *)
(* empty (EndRead = WouldBlock), then decide (Decide), then read again.   *)
(* The worker can append between EndRead and Decide: that gap is the race *)
(* of Codex round 4. The deadline, the write deadline of the open         *)
(* section, and a cancel request are events at any time.                   *)
(* Switch SelfCheck = TRUE is the revision 6 protocol (mutant): the       *)
(* worker sends `w`, reads the clock itself, and starts git with no grant;*)
(* the supervisor only records the section when it reads `w`.             *)
(* Switch StaleCancel = TRUE is the Codex round 5 mutant: the supervisor  *)
(* samples `cancel` once when a read pass starts (csnap) and decides on   *)
(* each `w` with that stale copy. The protocol reads `cancel` at the      *)
(* decision itself.                                                        *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS SelfCheck, StaleCancel, MaxReq

VARIABLES
    late,     \* the deadline has passed
    cancel,   \* a cancel request is pending
    wexp,     \* the open section is older than the write deadline
    pipe,     \* phase pipe contents, oldest first
    grant,    \* grant pipe: "none", "g", or "n" (EOF after close is "n")
    sec,      \* supervisor: a write section is open
    closed,   \* supervisor: no later request can be granted
    spc,      \* supervisor: "read", "decide", "done"
    wpc,      \* worker: "work", "wait", "git", "exited", "dead"
    reqs,     \* requests sent (bound)
    glock,    \* a git lock file is left
    csnap,    \* supervisor: cancel as sampled when the read pass started
    gac       \* history: a `g` was sent while a cancel was pending

aux == <<csnap, gac>>
vars == <<late, cancel, wexp, pipe, grant, sec, closed, spc, wpc, reqs, glock, csnap, gac>>

Init ==
    /\ late = FALSE /\ cancel = FALSE /\ wexp = FALSE
    /\ pipe = <<>> /\ grant = "none" /\ sec = FALSE /\ closed = FALSE
    /\ spc = "read" /\ wpc = "work" /\ reqs = 0 /\ glock = FALSE
    /\ csnap = FALSE /\ gac = FALSE

\* Events.
Deadline == ~late /\ late' = TRUE /\ UNCHANGED <<cancel, wexp, pipe, grant, sec, closed, spc, wpc, reqs, glock>> /\ UNCHANGED aux
Cancel   == ~cancel /\ cancel' = TRUE /\ UNCHANGED <<late, wexp, pipe, grant, sec, closed, spc, wpc, reqs, glock>> /\ UNCHANGED aux
WExpire  == sec /\ ~wexp /\ wexp' = TRUE /\ UNCHANGED <<late, cancel, pipe, grant, sec, closed, spc, wpc, reqs, glock>> /\ UNCHANGED aux

\* Worker.
Request ==
    /\ wpc = "work" /\ reqs < MaxReq /\ reqs' = reqs + 1
    /\ IF ~SelfCheck
       THEN pipe' = Append(pipe, "w") /\ wpc' = "wait"
       ELSE IF ~late
            THEN pipe' = Append(pipe, "w") /\ wpc' = "git"
            ELSE pipe' = pipe \o <<"w", "c">> /\ wpc' = "exited"
    /\ UNCHANGED <<late, cancel, wexp, grant, sec, closed, spc, glock>> /\ UNCHANGED aux

Await ==
    /\ wpc = "wait" /\ grant # "none"
    /\ wpc' = IF grant = "g" THEN "git" ELSE "exited"
    /\ grant' = "none"
    /\ UNCHANGED <<late, cancel, wexp, pipe, sec, closed, spc, reqs, glock>> /\ UNCHANGED aux

GitDone ==
    /\ wpc = "git" /\ wpc' = "work" /\ pipe' = Append(pipe, "c")
    /\ UNCHANGED <<late, cancel, wexp, grant, sec, closed, spc, reqs, glock>> /\ UNCHANGED aux

Exit ==
    /\ wpc = "work" /\ wpc' = "exited"
    /\ UNCHANGED <<late, cancel, wexp, pipe, grant, sec, closed, spc, reqs, glock>> /\ UNCHANGED aux

\* Supervisor.
\* The cancel value that the grant decision reads.
SeenCancel == IF StaleCancel THEN csnap ELSE cancel

ReadByte ==
    /\ spc = "read" /\ pipe # <<>> /\ pipe' = Tail(pipe)
    /\ IF Head(pipe) = "c"
       THEN sec' = FALSE /\ UNCHANGED <<grant, closed, wexp, gac>>
       ELSE IF SelfCheck
       THEN sec' = TRUE /\ wexp' = FALSE /\ UNCHANGED <<grant, closed, gac>>
       ELSE IF ~closed /\ ~SeenCancel /\ ~late
       THEN grant' = "g" /\ sec' = TRUE /\ wexp' = FALSE /\ UNCHANGED closed
            /\ gac' = (gac \/ cancel)
       ELSE grant' = "n" /\ closed' = TRUE /\ UNCHANGED <<sec, wexp, gac>>
    /\ UNCHANGED <<late, cancel, spc, wpc, reqs, glock, csnap>>

EndRead ==
    /\ spc = "read" /\ pipe = <<>> /\ spc' = "decide"
    /\ UNCHANGED <<late, cancel, wexp, pipe, grant, sec, closed, wpc, reqs, glock>> /\ UNCHANGED aux

Decide ==
    /\ spc = "decide"
    /\ IF wpc = "exited"
       THEN spc' = "done" /\ UNCHANGED <<closed, wpc, glock, grant>>
       ELSE IF (sec /\ wexp) \/ (~sec /\ (cancel \/ late))
       THEN /\ closed' = TRUE /\ spc' = "done" /\ wpc' = "dead"
            /\ glock' = (wpc = "git")
            /\ grant' = IF grant = "none" THEN "n" ELSE grant
       ELSE spc' = "read" /\ UNCHANGED <<closed, wpc, glock, grant>>
    /\ csnap' = cancel   \* the next read pass samples cancel (mutant only)
    /\ UNCHANGED <<late, cancel, wexp, pipe, sec, reqs, gac>>

Sup == ReadByte \/ EndRead \/ Decide
Next == Deadline \/ Cancel \/ WExpire \/ Request \/ Await \/ GitDone \/ Exit \/ Sup

\* Time passes: the deadline and the write deadline arrive (weak fairness).
Spec == Init /\ [][Next]_vars /\ WF_vars(Sup) /\ WF_vars(Await \/ GitDone)
        /\ WF_vars(Deadline) /\ WF_vars(WExpire)

\* A git lock file is left only by a kill past the write deadline.
NoEarlyLock == glock => wexp
\* The worker runs a lock-taking git command only inside a section that
\* the supervisor has recorded.
GitInsideSection == wpc = "git" => sec
\* After the closed state, no git command runs (except one killed at the
\* write deadline).
NoGitAfterClose == closed /\ ~wexp => wpc # "git"
\* No grant while a cancel is pending (Codex round 5).
NoGrantAfterCancel == ~gac
\* Every request gets an answer (or the worker ends).
Answered == (wpc = "wait") ~> (wpc # "wait")
\* The supervisor ends.
Ends == <>(spc = "done")
=============================================================================
