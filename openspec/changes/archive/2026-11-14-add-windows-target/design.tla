------------------------------ MODULE design ------------------------------
(***************************************************************************)
(* add-windows-target, design review. Extends the write handshake of       *)
(* add-giraph-v1 (supervise.tla, D10 revision 7) with the Windows parts of  *)
(* D2, D3, and D4:                                                          *)
(*  - D4 reader thread: a thread moves the worker bytes from the pipe       *)
(*    (pipe) into an mpsc channel (chan). The main loop reads only chan,    *)
(*    with try_recv; EndRead fires when chan is empty, also when bytes are  *)
(*    still in the pipe.                                                    *)
(*  - D4 transport. Duplex = TRUE: one duplex named pipe; a refusal cannot *)
(*    half-close, so the supervisor writes `n` once and then nothing.       *)
(*    Duplex = FALSE: two one-way pipes (Unix, or two one-way named pipes  *)
(*    on Windows); a refusal closes the grant pipe, every later read is EOF.*)
(*    SyncIO = TRUE: the duplex handle is synchronous, so the main thread's *)
(*    WriteFile waits while the reader thread is inside ReadFile on the     *)
(*    same handle (CreateFileW: "If this flag is not specified, then I/O    *)
(*    operations are serialized"). ClosedFlag: the closed state of D4.      *)
(*  - D4 link open: the worker opens the link by name; the open can fail    *)
(*    (LinkCanFail: an impostor took the one instance, the pid check       *)
(*    failed, any open error). FailOpen = TRUE is the code as it is today: *)
(*    worker_init finds no link and begin_write is a no-op.                 *)
(*  - D2 kill-on-close: when the supervisor dies (CanCrash: TerminateProcess*)
(*    at any step), the kernel closes its job handle and kills every member.*)
(*  - D3 console events (Console): Ctrl+Break or console close. The         *)
(*    supervisor's handler sets CANCEL. "close" ends the supervisor after   *)
(*    the budget (5 s, SPI_GETHUNGAPPTIMEOUT). SharedConsole = TRUE: the    *)
(*    worker tree is attached to the same console (D2 as written), so the   *)
(*    event reaches the worker and its git child too.                       *)
(* The worker variable stands for the worker and its one git child: "git"  *)
(* is a lock-taking git command in progress.                                *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS Duplex, SyncIO, ClosedFlag, LinkCanFail, FailOpen, CanCrash,
          KillOnClose, Console, SharedConsole, MaxReq

VARIABLES
    late,     \* the deadline has passed
    cancel,   \* CANCEL is set (signal, console event, or stop request)
    wexp,     \* the open section is older than the write deadline
    evt,      \* console event: "none", "break", "close"
    pipe,     \* worker -> supervisor bytes in the pipe buffer, oldest first
    chan,     \* bytes that the reader thread moved into the channel
    rd,       \* reader thread: "idle", "reading" (inside ReadFile), "eof"
    grant,    \* the worker's next read: "none", "g", "n", "eof" (sticky)
    sec,      \* supervisor: a write section is open
    closed,   \* supervisor: the closed state (no later grant)
    spc,      \* supervisor main thread: "read", "wg", "wn", "decide", "done"
    wpc,      \* worker: "work", "wait", "git", "exited", "dead"
    reqs,     \* requests sent (bound)
    link,     \* the worker's end of the link: "ok", "none"
    glock,    \* a git lock file is left
    salive,   \* the supervisor process exists
    killed,   \* history: the tree was killed by a supervisor death
    refused,  \* history: a refusal was sent
    gar       \* history: a grant was sent after a refusal

vars == <<late, cancel, wexp, evt, pipe, chan, rd, grant, sec, closed, spc,
          wpc, reqs, link, glock, salive, killed, refused, gar>>
env  == <<late, cancel, wexp, evt>>
sup  == <<grant, sec, closed, spc, refused, gar>>
wrk  == <<wpc, reqs, link>>
rdr  == <<chan, rd>>
proc == <<glock, salive, killed>>

Running == {"work", "wait", "git"}

TypeOK ==
    /\ {late, cancel, wexp, sec, closed, glock, salive, killed, refused, gar} \subseteq BOOLEAN
    /\ evt \in {"none", "break", "close"}
    /\ rd \in {"idle", "reading", "eof"}
    /\ grant \in {"none", "g", "n", "eof"}
    /\ spc \in {"read", "wg", "wn", "decide", "done"}
    /\ wpc \in Running \cup {"exited", "dead"}
    /\ reqs \in 0..MaxReq /\ link \in {"ok", "none"}
    /\ Len(pipe) <= 2 * MaxReq /\ Len(chan) <= 2 * MaxReq

Init ==
    /\ late = FALSE /\ cancel = FALSE /\ wexp = FALSE /\ evt = "none"
    /\ pipe = <<>> /\ chan = <<>> /\ rd = "idle" /\ grant = "none"
    /\ sec = FALSE /\ closed = FALSE /\ spc = "read"
    /\ wpc = "work" /\ reqs = 0
    /\ link \in (IF LinkCanFail THEN {"ok", "none"} ELSE {"ok"})
    /\ glock = FALSE /\ salive = TRUE /\ killed = FALSE
    /\ refused = FALSE /\ gar = FALSE

(* Events *)
Deadline == ~late /\ late' = TRUE
    /\ UNCHANGED <<cancel, wexp, evt, pipe, sup, wrk, rdr, proc>>
WExpire == sec /\ ~wexp /\ wexp' = TRUE
    /\ UNCHANGED <<late, cancel, evt, pipe, sup, wrk, rdr, proc>>
\* A cancel that reaches the supervisor only (SIGINT/SIGTERM/SIGHUP on Unix,
\* Ctrl+C on Windows: the worker group has Ctrl+C disabled, a stop request).
Cancel == ~cancel /\ cancel' = TRUE
    /\ UNCHANGED <<late, wexp, evt, pipe, sup, wrk, rdr, proc>>
\* Ctrl+Break or console close: the handler of the supervisor sets CANCEL.
\* Shared console (SharedConsole): the console also delivers the event to the
\* worker and its git child, which are attached at that moment. The worker
\* has no handler (D3) and ends; git can end without its lock cleanup.
ConsoleEvt ==
    /\ Console /\ evt = "none" /\ evt' \in {"break", "close"} /\ cancel' = TRUE
    /\ IF SharedConsole /\ wpc \in Running
       THEN wpc' = "dead" /\ glock' = (glock \/ wpc = "git")
       ELSE UNCHANGED <<wpc, glock>>
    /\ UNCHANGED <<late, wexp, pipe, sup, reqs, link, rdr, salive, killed>>

\* The supervisor dies. The kernel closes its handles; with kill-on-close the
\* close of the last job handle kills every member of the job (D2).
Die ==
    /\ salive' = FALSE
    /\ IF KillOnClose
       THEN /\ wpc' = IF wpc \in Running THEN "dead" ELSE wpc
            /\ glock' = (glock \/ wpc = "git")
            /\ killed' = (killed \/ wpc \in Running)
       ELSE UNCHANGED <<wpc, glock, killed>>
Crash == CanCrash /\ salive /\ Die
    /\ UNCHANGED <<env, pipe, sup, reqs, link, rdr>>
\* Console close: the budget of the handler passes, the system ends it (D3).
Forced == evt = "close" /\ salive /\ spc # "done" /\ Die
    /\ UNCHANGED <<env, pipe, sup, reqs, link, rdr>>

(* Worker *)
Request ==
    /\ wpc = "work" /\ reqs < MaxReq /\ reqs' = reqs + 1
    /\ IF link = "ok"
       THEN pipe' = Append(pipe, "w") /\ wpc' = "wait"
       ELSE pipe' = pipe /\ wpc' = IF FailOpen THEN "git" ELSE "work"
    /\ UNCHANGED <<env, sup, link, rdr, proc>>

\* After a refusal the worker can go on and request again (a second `w`).
Await ==
    /\ wpc = "wait" /\ grant \in {"g", "n", "eof"}
    /\ IF grant = "g" THEN wpc' = "git" ELSE wpc' \in {"work", "exited"}
    /\ grant' = IF grant = "eof" THEN "eof" ELSE "none"
    /\ UNCHANGED <<env, pipe, sec, closed, spc, refused, gar, reqs, link, rdr, proc>>

GitDone ==
    /\ wpc = "git" /\ wpc' = "work"
    /\ pipe' = IF link = "ok" THEN Append(pipe, "c") ELSE pipe
    /\ UNCHANGED <<env, sup, reqs, link, rdr, proc>>

Exit == wpc = "work" /\ wpc' = "exited"
    /\ UNCHANGED <<env, pipe, sup, reqs, link, rdr, proc>>

(* Reader thread (D4): dies with the supervisor process. *)
REnter == salive /\ rd = "idle" /\ rd' = "reading"
    /\ UNCHANGED <<env, pipe, sup, wrk, chan, proc>>
RGot == salive /\ rd = "reading" /\ pipe # <<>>
    /\ chan' = Append(chan, Head(pipe)) /\ pipe' = Tail(pipe) /\ rd' = "idle"
    /\ UNCHANGED <<env, sup, wrk, proc>>
REof == salive /\ rd = "reading" /\ pipe = <<>> /\ wpc \notin Running /\ rd' = "eof"
    /\ UNCHANGED <<env, pipe, sup, wrk, chan, proc>>

(* Supervisor main thread *)
Ok == ~cancel /\ ~late /\ (ClosedFlag => ~closed)
\* A synchronous handle serializes the write behind the reader's ReadFile.
CanWrite == ~SyncIO \/ rd # "reading"

ReadByte ==
    /\ salive /\ spc = "read" /\ chan # <<>> /\ chan' = Tail(chan)
    /\ IF Head(chan) = "c"
       THEN /\ sec' = FALSE
            /\ UNCHANGED <<grant, closed, spc, refused, gar, wexp>>
       ELSE IF Ok
       THEN \* the one decision point: grant and record the section
            /\ sec' = TRUE /\ wexp' = FALSE /\ spc' = "wg"
            /\ gar' = (gar \/ refused)
            /\ UNCHANGED <<grant, closed, refused>>
       ELSE IF Duplex
       THEN \* no half-close: `n` once, then nothing (with the closed flag)
            /\ refused' = TRUE /\ closed' = TRUE
            /\ spc' = IF ClosedFlag /\ closed THEN "read" ELSE "wn"
            /\ UNCHANGED <<grant, sec, wexp, gar>>
       ELSE \* `n`, then the grant pipe closes: EOF for every later read
            /\ refused' = TRUE /\ closed' = TRUE /\ grant' = "eof"
            /\ UNCHANGED <<sec, wexp, spc, gar>>
    /\ UNCHANGED <<late, cancel, evt, pipe, rd, wrk, proc>>

WriteG == salive /\ spc = "wg" /\ CanWrite /\ grant' = "g" /\ spc' = "read"
    /\ UNCHANGED <<env, pipe, sec, closed, refused, gar, wrk, rdr, proc>>
WriteN == salive /\ spc = "wn" /\ CanWrite /\ grant' = "n" /\ spc' = "read"
    /\ UNCHANGED <<env, pipe, sec, closed, refused, gar, wrk, rdr, proc>>

EndRead == salive /\ spc = "read" /\ chan = <<>> /\ spc' = "decide"
    /\ UNCHANGED <<env, pipe, grant, sec, closed, refused, gar, wrk, rdr, proc>>

\* As supervise.tla Decide; TerminateJobObject is the kill.
Decide ==
    /\ salive /\ spc = "decide"
    /\ IF wpc \notin Running
       THEN spc' = "done" /\ UNCHANGED <<closed, wpc, glock>>
       ELSE IF (sec /\ wexp) \/ (~sec /\ (cancel \/ late))
       THEN /\ closed' = TRUE /\ spc' = "done" /\ wpc' = "dead"
            /\ glock' = (glock \/ wpc = "git")
       ELSE spc' = "read" /\ UNCHANGED <<closed, wpc, glock>>
    /\ UNCHANGED <<env, pipe, grant, sec, refused, gar, reqs, link, rdr, salive, killed>>

Sup == ReadByte \/ WriteG \/ WriteN \/ EndRead \/ Decide
Rdr == REnter \/ RGot \/ REof
Next == Deadline \/ WExpire \/ Cancel \/ ConsoleEvt \/ Crash \/ Forced
     \/ Request \/ Await \/ GitDone \/ Exit \/ Rdr \/ Sup

Spec == Init /\ [][Next]_vars /\ WF_vars(Sup) /\ WF_vars(Rdr)
        /\ WF_vars(Await \/ GitDone) /\ WF_vars(Deadline) /\ WF_vars(WExpire)
        /\ WF_vars(Forced)

(* Safety *)
\* supervise.tla: a lock file is left only by a kill past the write deadline.
NoEarlyLock == glock => wexp
\* Accepted exception (Unix: SIGKILL of the supervisor and the B4 watchdog):
\* the tree dies with its supervisor.
NoEarlyLockUnlessKilled == glock => (wexp \/ killed)
GitInsideSection == wpc = "git" => sec
NoGitAfterClose == (closed /\ ~wexp) => wpc # "git"
NoGrantAfterRefusal == ~gar
\* No member of the tree runs after its supervisor is gone (Unix: B4).
NoOrphan == ~salive => wpc \notin Running
\* `run` returns only with the tree ended.
TreeEndsWithRun == spc = "done" => wpc \notin Running

(* Liveness *)
Answered == (wpc = "wait") ~> (wpc # "wait")
Ends == <>(spc = "done" \/ ~salive)
=============================================================================
