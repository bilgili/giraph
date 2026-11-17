------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-cli-queries: the life of one `giraph q` process (design D4, D8)     *)
(* beside a running `giraph mcp` on one index store slot.                  *)
(*                                                                         *)
(* q: the `giraph q` process. It resolves its view QV and runs the slot    *)
(*    advance of add-mcp-query-server D8: read the slot revision, fold on  *)
(*    the blocking pool when the slot is behind, compare-and-set the slot  *)
(*    in one store transaction, then read at QV. A second "moved" gives    *)
(*    `index busy; retry`. The call runs under the deadline (D4 step 6).   *)
(*    A timeout drops the call future; a blocking fold keeps running.      *)
(*    Then the command prints, closes the session, and drops the runtime.  *)
(*    DropWaits = TRUE is the Drop of a tokio Runtime: it waits for each   *)
(*    spawn_blocking task. DropWaits = FALSE is shutdown_background (fix). *)
(* m: the `giraph mcp` server with its own view MV, the same protocol      *)
(*    with an atomic fold and commit (no time).                            *)
(*                                                                         *)
(* Time: `clock` moves only while q waits, so no q step is late.           *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    QV, MV,      \* the views of q and m
    Deadline,    \* GIRAPH_MCP_DEADLINE_SECS, in ticks
    Work,        \* the ticks of the fold of q
    Slack,       \* the ticks that q can take to exit after the deadline
    DropWaits    \* TRUE: the runtime Drop waits for blocking tasks

None == "none"
Revs == {QV, MV}

VARIABLES
    rev, data,          \* the slot revision and the slot rows (one commit sets both)
    qpc, qseen, qtries, qans, task, clock,
    mpc, mseen, mtries, mans

vars == <<rev, data, qpc, qseen, qtries, qans, task, clock, mpc, mseen, mtries, mans>>

Active == {"ensure", "fold", "read"}

Init ==
    /\ rev \in Revs \cup {None}
    /\ data = rev
    /\ qpc = "ensure" /\ qseen = None /\ qtries = 0 /\ qans = None
    /\ task = "none" /\ clock = 0
    /\ mpc = "ensure" /\ mseen = None /\ mtries = 0 /\ mans = None

-----------------------------------------------------------------------------
(* q, the `giraph q` process *)

QEnsure ==
    /\ qpc = "ensure" /\ clock < Deadline
    /\ qseen' = rev
    /\ IF rev = QV
       THEN /\ qpc' = "read" /\ UNCHANGED task
       ELSE /\ qpc' = "fold" /\ task' = "running"
    /\ UNCHANGED <<rev, data, qtries, qans, clock, mpc, mseen, mtries, mans>>

\* The store transaction: compare-and-set of the slot revision and the rows.
QCommit ==
    /\ qpc = "fold" /\ task = "done" /\ clock < Deadline
    /\ IF rev = qseen
       THEN /\ rev' = QV /\ data' = QV /\ qpc' = "read"
            /\ UNCHANGED qtries
       ELSE /\ UNCHANGED <<rev, data>>
            /\ IF qtries = 0
               THEN qpc' = "ensure" /\ qtries' = 1
               ELSE qpc' = "printed" /\ UNCHANGED qtries   \* index busy; retry
    /\ task' = "none"
    /\ UNCHANGED <<qseen, qans, clock, mpc, mseen, mtries, mans>>

QRead ==
    /\ qpc = "read" /\ clock < Deadline
    /\ IF rev = QV
       THEN /\ qans' = data /\ qpc' = "printed" /\ UNCHANGED qtries
       ELSE /\ UNCHANGED qans
            /\ IF qtries = 0
               THEN qpc' = "ensure" /\ qtries' = 1
               ELSE qpc' = "printed" /\ UNCHANGED qtries
    /\ UNCHANGED <<rev, data, qseen, task, clock, mpc, mseen, mtries, mans>>

\* tokio::time::timeout drops the call future; a running blocking task
\* stays, and its store commit never runs.
QTimeout ==
    /\ qpc \in Active /\ clock >= Deadline
    /\ qpc' = "printed"
    /\ UNCHANGED <<rev, data, qseen, qtries, qans, task, clock, mpc, mseen, mtries, mans>>

QClose ==
    /\ qpc = "printed"
    /\ qpc' = "closed"
    /\ UNCHANGED <<rev, data, qseen, qtries, qans, task, clock, mpc, mseen, mtries, mans>>

QDrop ==
    /\ qpc = "closed" /\ (~DropWaits \/ task # "running")
    /\ qpc' = "exited"
    /\ UNCHANGED <<rev, data, qseen, qtries, qans, task, clock, mpc, mseen, mtries, mans>>

TaskDone ==
    /\ task = "running" /\ clock >= Work /\ qpc # "exited"
    /\ task' = "done"
    /\ UNCHANGED <<rev, data, qpc, qseen, qtries, qans, clock, mpc, mseen, mtries, mans>>

\* Time passes only while q waits: on its fold, or on the runtime Drop.
\* A due timeout or a due task end comes first.
Tick ==
    /\ clock < Deadline + Slack + 1
    /\ ~(task = "running" /\ clock >= Work)
    /\ ~(qpc \in Active /\ clock >= Deadline)
    /\ \/ qpc = "fold" /\ task = "running"
       \/ qpc = "closed" /\ DropWaits /\ task = "running"
       \/ qpc = "exited"
    /\ clock' = clock + 1
    /\ UNCHANGED <<rev, data, qpc, qseen, qtries, qans, task, mpc, mseen, mtries, mans>>

-----------------------------------------------------------------------------
(* m, the `giraph mcp` server *)

MEnsure ==
    /\ mpc = "ensure"
    /\ mseen' = rev
    /\ mpc' = IF rev = MV THEN "read" ELSE "commit"
    /\ UNCHANGED <<rev, data, qpc, qseen, qtries, qans, task, clock, mtries, mans>>

MCommit ==
    /\ mpc = "commit"
    /\ IF rev = mseen
       THEN /\ rev' = MV /\ data' = MV /\ mpc' = "read" /\ UNCHANGED mtries
       ELSE /\ UNCHANGED <<rev, data>>
            /\ IF mtries = 0 THEN mpc' = "ensure" /\ mtries' = 1
               ELSE mpc' = "done" /\ UNCHANGED mtries
    /\ UNCHANGED <<qpc, qseen, qtries, qans, task, clock, mseen, mans>>

MRead ==
    /\ mpc = "read"
    /\ IF rev = MV
       THEN /\ mans' = data /\ mpc' = "done" /\ UNCHANGED mtries
       ELSE /\ UNCHANGED mans
            /\ IF mtries = 0 THEN mpc' = "ensure" /\ mtries' = 1
               ELSE mpc' = "done" /\ UNCHANGED mtries
    /\ UNCHANGED <<rev, data, qpc, qseen, qtries, qans, task, clock, mseen>>

\* Both processes have ended: the run ends (no deadlock).
Terminated ==
    /\ qpc = "exited" /\ mpc = "done"
    /\ UNCHANGED vars

Next ==
    \/ Terminated
    \/ QEnsure \/ QCommit \/ QRead \/ QTimeout \/ QClose \/ QDrop
    \/ TaskDone \/ Tick
    \/ MEnsure \/ MCommit \/ MRead

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ rev \in Revs \cup {None} /\ data \in Revs \cup {None}
    /\ qpc \in Active \cup {"printed", "closed", "exited"}
    /\ task \in {"none", "running", "done"}
    /\ clock \in 0..(Deadline + Slack + 1)

\* One store commit sets the revision and the rows, so a process that
\* exits during a fold or an open transaction leaves no mixed slot.
SlotConsistent == data = rev

\* R1 of add-mcp-query-server: each process answers from its own view.
OwnView == /\ qans \in {None, QV}
           /\ mans \in {None, MV}

\* D4 step 6: the deadline bounds the command. After the deadline and the
\* slack, the process has exited.
ExitsAfterDeadline == clock > Deadline + Slack => qpc = "exited"
=============================================================================
