------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-work-memory: concurrent appends to findings.jsonl (design D4, D5).  *)
(*                                                                         *)
(* Each writer is one server process (or one HTTP session thread). It     *)
(* records PerWriter findings, one after the other. One record_finding     *)
(* request runs these steps:                                               *)
(*   "store"  the view, the slot advance, and the nodes read; a CORRUPT    *)
(*            store error makes Server::call run call_once once more;      *)
(*   "check"  the size check of D4 step 2;                                 *)
(*   "write"  one write(2) in append mode (D4 step 4). A fault (disk full, *)
(*            a quota, a network file system) can tear it: only a proper   *)
(*            prefix lands, and the tool replies an error;                 *)
(*   "post"   only when PostAppendStep: a fallible store step after the    *)
(*            append inside the retry (add-multi-repo-graph D5 puts the    *)
(*            CORRUPT retry in on_view, around the whole tool closure);    *)
(*   "reply"  the client gets the result, or, when ClientRetry, the        *)
(*            request is dropped by the deadline or a cancel after the     *)
(*            blocking append started, and the client sends the finding    *)
(*            again.                                                       *)
(*                                                                         *)
(* The file is a sequence of tokens: <<"B", f>> and <<"E", f>> bracket the *)
(* JSON text of finding f, and NL is the newline. The reader (D5) splits   *)
(* at NL, skips the last part (no newline) and empty parts, and keeps a    *)
(* part that is exactly B(f) E(f). A torn write lands any proper, non-empty *)
(* prefix of the record (a short write on ENOSPC, EDQUOT, or EFBIG).       *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Writers,        \* the server processes
    PerWriter,      \* the findings of one writer
    MaxLines,       \* MAX_FILE, counted in records
    MaxTorn,        \* torn writes in one behaviour
    LeadNL,         \* TRUE: each write is "\n" + line + "\n" (fix)
    ClientRetry,    \* TRUE: a dropped request is sent again
    PostAppendStep  \* TRUE: a fallible store step follows the append

VARIABLES
    file,     \* the token sequence of findings.jsonl
    pc,       \* the step of each writer
    n,        \* the index of the finding that each writer sends
    attempt,  \* the call_once attempt of the current request (1 or 2)
    recs,     \* appended records, full and torn
    torn,     \* torn writes so far
    written,  \* findings whose write landed whole
    failed,   \* findings whose write was short (the tool replied an error)
    resent    \* resends so far (bounded, so the state space is finite)

vars == <<file, pc, n, attempt, recs, torn, written, failed, resent>>

F == Writers \X (1..PerWriter)
NL == <<"NL">>
B(f) == <<"B", f>>
E(f) == <<"E", f>>
Lead == IF LeadNL THEN <<NL>> ELSE <<>>
Full(f) == Lead \o <<B(f), E(f), NL>>
Torn(f, k) == SubSeq(Full(f), 1, k)
Cur(w) == <<w, n[w]>>

(* The reader of D5: the parts between newlines; the part after the last  *)
(* newline has none, so it is skipped.                                    *)
RECURSIVE Split(_, _, _)
Split(s, cur, acc) ==
    IF s = <<>> THEN acc
    ELSE IF Head(s) = NL THEN Split(Tail(s), <<>>, Append(acc, cur))
    ELSE Split(Tail(s), Append(cur, Head(s)), acc)

Parts == Split(file, <<>>, <<>>)
Good(p) == Len(p) = 2 /\ p[1][1] = "B" /\ p[2][1] = "E" /\ p[1][2] = p[2][2]
Count(f) == Cardinality({k \in DOMAIN Parts : Good(Parts[k]) /\ Parts[k][1][2] = f})
Parsed == {f \in F : Count(f) > 0}

Init ==
    /\ file = <<>>
    /\ pc = [w \in Writers |-> "idle"]
    /\ n = [w \in Writers |-> 1]
    /\ attempt = [w \in Writers |-> 1]
    /\ recs = 0
    /\ torn = 0
    /\ written = {}
    /\ failed = {}
    /\ resent = 0

Done(w) ==   \* the request ends; the next finding comes
    /\ pc' = [pc EXCEPT ![w] = "idle"]
    /\ n' = [n EXCEPT ![w] = @ + 1]

Begin(w) ==
    /\ pc[w] = "idle" /\ n[w] <= PerWriter
    /\ pc' = [pc EXCEPT ![w] = "store"]
    /\ attempt' = [attempt EXCEPT ![w] = 1]
    /\ UNCHANGED <<file, n, recs, torn, written, failed, resent>>

StoreOk(w) ==
    /\ pc[w] = "store"
    /\ pc' = [pc EXCEPT ![w] = "check"]
    /\ UNCHANGED <<file, n, attempt, recs, torn, written, failed, resent>>

\* A CORRUPT error: one retry of call_once, then a tool error and no line.
StoreCorrupt(w) ==
    /\ pc[w] = "store"
    /\ IF attempt[w] = 1
       THEN /\ attempt' = [attempt EXCEPT ![w] = 2]
            /\ UNCHANGED <<pc, n>>
       ELSE /\ Done(w)
            /\ UNCHANGED attempt
    /\ UNCHANGED <<file, recs, torn, written, failed, resent>>

\* D4 step 2. The check and the write are two steps, so two writers can
\* both pass it.
Check(w) ==
    /\ pc[w] = "check"
    /\ IF recs < MaxLines
       THEN /\ pc' = [pc EXCEPT ![w] = "write"]
            /\ UNCHANGED n
       ELSE Done(w)   \* "findings.jsonl is full"
    /\ UNCHANGED <<file, attempt, recs, torn, written, failed, resent>>

\* D4 step 4: one write(2) in append mode lands at the end, whole.
WriteFull(w) ==
    /\ pc[w] = "write"
    /\ file' = file \o Full(Cur(w))
    /\ recs' = recs + 1
    /\ written' = written \cup {Cur(w)}
    /\ pc' = [pc EXCEPT ![w] = IF PostAppendStep THEN "post" ELSE "reply"]
    /\ UNCHANGED <<n, attempt, torn, failed, resent>>

\* A short write: a proper prefix lands; the tool reports an error and
\* never writes a second time.
WriteTorn(w) ==
    /\ pc[w] = "write" /\ torn < MaxTorn
    /\ \E k \in 1..(Len(Full(Cur(w))) - 1) : file' = file \o Torn(Cur(w), k)
    /\ recs' = recs + 1
    /\ torn' = torn + 1
    /\ failed' = failed \cup {Cur(w)}
    /\ Done(w)
    /\ UNCHANGED <<attempt, written, resent>>

PostOk(w) ==
    /\ pc[w] = "post"
    /\ pc' = [pc EXCEPT ![w] = "reply"]
    /\ UNCHANGED <<file, n, attempt, recs, torn, written, failed, resent>>

\* A CORRUPT error after the append: Server::call runs call_once again.
PostCorrupt(w) ==
    /\ pc[w] = "post" /\ attempt[w] = 1
    /\ attempt' = [attempt EXCEPT ![w] = 2]
    /\ pc' = [pc EXCEPT ![w] = "store"]
    /\ UNCHANGED <<file, n, recs, torn, written, failed, resent>>

Ack(w) ==
    /\ pc[w] = "reply"
    /\ Done(w)
    /\ UNCHANGED <<file, attempt, recs, torn, written, failed, resent>>

\* The deadline or a cancel dropped the request after the blocking append
\* started; the client did not get the answer and sends the finding again.
Dropped(w) ==
    /\ ClientRetry /\ pc[w] = "reply" /\ resent < 1
    /\ pc' = [pc EXCEPT ![w] = "idle"]
    /\ resent' = resent + 1
    /\ UNCHANGED <<file, n, attempt, recs, torn, written, failed>>

\* Every writer has sent all its findings: the run ends (no deadlock).
Terminated ==
    /\ \A w \in Writers : pc[w] = "idle" /\ n[w] > PerWriter
    /\ UNCHANGED vars

Next ==
    \/ Terminated
    \/ \E w \in Writers :
        \/ Begin(w) \/ StoreOk(w) \/ StoreCorrupt(w) \/ Check(w)
        \/ WriteFull(w) \/ WriteTorn(w) \/ PostOk(w) \/ PostCorrupt(w)
        \/ Ack(w) \/ Dropped(w)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ pc \in [Writers -> {"idle", "store", "check", "write", "post", "reply"}]
    /\ n \in [Writers -> 1..(PerWriter + 1)]
    /\ attempt \in [Writers -> {1, 2}]
    /\ written \subseteq F
    /\ failed \subseteq F

\* D4: "a torn line ... costs one finding and no other". A whole write is
\* never lost, also after a torn write of another writer.
WholeWriteParses == \A f \in written : f \in Parsed

\* D4: the retry of Server::call never appends a line twice. Under a
\* client resend it states "exactly once"; the design gives "at least once".
AtMostOnce == \A f \in F : Count(f) <= 1

\* D4: "the file can grow a few lines past MAX_FILE": at most one record
\* per concurrent writer.
SizeBound == recs <= MaxLines - 1 + Cardinality(Writers)

\* Every parsed finding was sent by a writer (no finding made by a glue).
NoFalseFinding == Parsed \subseteq (written \cup failed)

\* An error reply after a short write means "no line". Expected to fail:
\* a short write that loses only the last newline parses when the next
\* record starts with its leading newline.
ErrorMeansAbsent == \A f \in failed \ written : f \notin Parsed
=============================================================================
