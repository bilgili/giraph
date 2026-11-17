------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-document-ingest, design review model (revision 3).                  *)
(*                                                                         *)
(* Revision 1 (the design author) abstracted the queue files into one      *)
(* sequence and removed a line when its own step ended. The code does not  *)
(* do that: `queue::drain_within` unlinks the sealed file once, after its   *)
(* LAST line (step 5). A killed drain child runs every line of the sealed  *)
(* file again from the first line. Revision 2 models that faithfully:     *)
(* `openQ` is `docs.queue`, `sealed` is `docs.queue.draining`, `pos` is    *)
(* the line of the running step.                                           *)
(*                                                                         *)
(* Revision 2 also models what revision 1 left out:                        *)
(* - The supervisor deadline (D10): a drain child gets `Budget` extractor  *)
(*   tries; after that the supervisor kills it. The number of deadline     *)
(*   kills is NOT bounded. Revision 1 bounded every kill by MaxKill, so    *)
(*   L1 `Drained` held by assumption.                                      *)
(* - Blobs that always fail (`Bad`): an extractor that hangs on a PDF.     *)
(* - The extractor process group (D3): a kill of the drain child while an *)
(*   extractor runs. On Unix `WorkerTree::spawn` puts the extractor in a   *)
(*   new process group, so the group kill of the drain does not reach it.  *)
(* - The version binding (D4): the fingerprint comes from one version      *)
(*   probe, but each extract request starts a new process, which can run   *)
(*   a newer extractor (`Upgrade`).                                        *)
(* - A published entry that is not valid JSON (`BadVal`): `open_private`   *)
(*   forces `truncate(false)`, so a reused `.tmp-<pid>-<n>` name keeps a    *)
(*   stale tail. The writer counts a present file as done; the reader      *)
(*   treats an invalid file as absent.                                     *)
(*                                                                         *)
(* Revision 3 adds FixHead: a queue line is only a trigger. The first      *)
(* line of a drain child extracts the documents of the worktree HEAD (the  *)
(* newest appended commit here); every later line of that child is done    *)
(* at once. The server reads only `source_head`, so the documents of an    *)
(* older commit have no reader.                                            *)
(*                                                                         *)
(* An entry value is <<writer, version of the process that answered>>.    *)
(* The fingerprint is the probed version (`Vers`).                         *)
(*                                                                         *)
(* Fix flags (review findings):                                            *)
(*   FixMark    - a failure marker <fp>/<blob>.failed with a TTL; the      *)
(*                drain skips a marked blob; `giraph docs --rev` does not. *)
(*                The model has no TTL expiry (TTL 24 h >> deadline).      *)
(*   FixTree    - the drain child ends its extractor tree on SIGTERM and   *)
(*                in the supervisor-death path.                            *)
(*   FixVersion - each extract answer carries `version`; a mismatch with   *)
(*                the probe is Transient (the line stays, re-probe).       *)
(*   FixExcl    - the temp file opens with `create_new` (O_EXCL).          *)
(*   FixHead    - the drain extracts the HEAD tree once per child.         *)
(* Mutants of revision 1: Replace (rename replaces), UnlinkFirst (the      *)
(* sealed file goes before its lines are done).                            *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    NB,          \* documents (blobs) 1..NB
    NL,          \* source commits 1..NL; Docs(l) = 1..l (capped at NB)
    Bad,         \* blobs that always fail (subset of 1..NB)
    Budget,      \* extractor tries that complete before the deadline kill
    MaxKill,     \* other kills (watch --stop, crash) in one behavior
    MaxFail,     \* transient failures of good blobs in one behavior
    MaxUpgrade,  \* extractor upgrades in one behavior
    Replace, UnlinkFirst,
    FixMark, FixTree, FixVersion, FixExcl, FixHead

Procs == {"drain", "manual"}
Blobs == 1..NB
Lines == 1..NL
Vers == 1..(1 + MaxUpgrade)
Docs(l) == {b \in Blobs : b <= l}
None == <<"none", 0>>
Val(p, v) == <<p, v>>
BadVal(v) == <<"bad", v>>
Valid(e) == e[1] \in Procs
Range(s) == {s[i] : i \in DOMAIN s}
Running == {"line", "work", "extract", "write"}

VARIABLES
    appended,  \* lines that the hooks appended so far (1..appended)
    openQ,     \* docs.queue
    sealed,    \* docs.queue.draining
    pos,       \* index in `sealed` of the running line, 0 when none
    entry,     \* [Vers -> [Blobs -> value]]: the store, by fingerprint
    cache,     \* the server entry cache, same shape
    mark,      \* [Vers -> SUBSET Blobs]: failure markers (FixMark)
    pc,        \* [Procs -> state]
    todo,      \* [Procs -> SUBSET Blobs]
    cur,       \* [Procs -> Blobs \cup {0}]
    probe,     \* [Procs -> version of the probe, 0 when none]
    ansVer,    \* [Procs -> version of the running extractor process]
    ticks,     \* extractor tries of the running drain child
    ext,       \* [Procs -> BOOLEAN]: an extractor process runs
    orphaned,  \* an extractor outlived its drain child
    failedIn,  \* [Lines -> SUBSET Blobs]: failed tries in the last run of l
    removed,   \* lines that left the queue
    hd,        \* FixHead: the HEAD that the drain child read, 0 when none
    ver, upgrades, kills, fails

vars == <<appended, openQ, sealed, pos, entry, cache, mark, pc, todo, cur,
          probe, ansVer, ticks, ext, orphaned, failedIn, removed, hd,
          ver, upgrades, kills, fails>>

Init ==
    /\ appended = 0
    /\ openQ = <<>>
    /\ sealed = <<>>
    /\ pos = 0
    /\ entry = [f \in Vers |-> [b \in Blobs |-> None]]
    /\ cache = [f \in Vers |-> [b \in Blobs |-> None]]
    /\ mark = [f \in Vers |-> {}]
    /\ pc = [p \in Procs |-> "idle"]
    /\ todo = [p \in Procs |-> {}]
    /\ cur = [p \in Procs |-> 0]
    /\ probe = [p \in Procs |-> 0]
    /\ ansVer = [p \in Procs |-> 0]
    /\ ticks = 0
    /\ ext = [p \in Procs |-> FALSE]
    /\ orphaned = FALSE
    /\ failedIn = [l \in Lines |-> {}]
    /\ removed = {}
    /\ hd = 0
    /\ ver = 1
    /\ upgrades = 0
    /\ kills = 0
    /\ fails = 0

\* The writer presence rule of D12 step 5: a file exists.
Missing(f) == {b \in Blobs : entry[f][b] = None}
Skip(f) == IF FixMark THEN mark[f] ELSE {}

\* A failed try of the drain child counts for its line; with FixHead it
\* counts for every line of the sealed file (one tree for the whole child).
AddFail(b) ==
    IF FixHead
       THEN [x \in Lines |-> IF x \in Range(sealed) THEN failedIn[x] \cup {b} ELSE failedIn[x]]
       ELSE [failedIn EXCEPT ![sealed[pos]] = @ \cup {b}]

\* A hook appends the next source commit.
HookAppend ==
    /\ appended < NL
    /\ appended' = appended + 1
    /\ openQ' = Append(openQ, appended + 1)
    /\ UNCHANGED <<sealed, pos, entry, cache, mark, pc, todo, cur, probe, ansVer,
                   ticks, ext, orphaned, failedIn, removed, hd, ver, upgrades, kills, fails>>

\* A user installs a newer extractor (same command line, new version).
Upgrade ==
    /\ upgrades < MaxUpgrade
    /\ ver' = ver + 1
    /\ upgrades' = upgrades + 1
    /\ UNCHANGED <<appended, openQ, sealed, pos, entry, cache, mark, pc, todo, cur,
                   probe, ansVer, ticks, ext, orphaned, failedIn, removed, hd, kills, fails>>

\* A drain child starts: version probe, then drain step 3 (the sealed file
\* first, else seal the open file).
DStart ==
    /\ pc["drain"] = "idle"
    /\ sealed /= <<>> \/ openQ /= <<>>
    /\ probe' = [probe EXCEPT !["drain"] = ver]
    /\ IF sealed = <<>>
          THEN /\ sealed' = openQ
               /\ openQ' = <<>>
               /\ removed' = IF UnlinkFirst THEN removed \cup Range(openQ) ELSE removed
          ELSE UNCHANGED <<sealed, openQ, removed>>
    /\ pos' = 1
    /\ ticks' = 0
    /\ pc' = [pc EXCEPT !["drain"] = "line"]
    /\ UNCHANGED <<appended, entry, cache, mark, todo, cur, ansVer, ext, orphaned,
                   failedIn, hd, ver, upgrades, kills, fails>>

\* The Drainer step for the line at `pos`: the documents with no entry.
\* FixHead: the first line of the child takes the HEAD tree; later lines
\* of the same child have nothing to do.
LineStart ==
    /\ pc["drain"] = "line"
    /\ LET l == sealed[pos]
           f == probe["drain"]
       IN IF ~FixHead
             THEN /\ todo' = [todo EXCEPT !["drain"] = (Docs(l) \cap Missing(f)) \ Skip(f)]
                  /\ failedIn' = [failedIn EXCEPT ![l] = {}]
                  /\ UNCHANGED hd
             ELSE IF hd = 0
                     THEN /\ hd' = appended
                          /\ todo' = [todo EXCEPT !["drain"] = (Docs(appended) \cap Missing(f)) \ Skip(f)]
                          /\ failedIn' = [x \in Lines |-> IF x \in Range(sealed) THEN {} ELSE failedIn[x]]
                     ELSE /\ todo' = [todo EXCEPT !["drain"] = {}]
                          /\ UNCHANGED <<hd, failedIn>>
    /\ pc' = [pc EXCEPT !["drain"] = "work"]
    /\ UNCHANGED <<appended, openQ, sealed, pos, entry, cache, mark, cur, probe, ansVer,
                   ticks, ext, orphaned, removed, ver, upgrades, kills, fails>>

\* `giraph docs --rev` for the last commit, once. It ignores the markers.
MStart ==
    /\ pc["manual"] = "idle"
    /\ probe' = [probe EXCEPT !["manual"] = ver]
    /\ todo' = [todo EXCEPT !["manual"] = Docs(NL) \cap Missing(ver)]
    /\ pc' = [pc EXCEPT !["manual"] = "work"]
    /\ UNCHANGED <<appended, openQ, sealed, pos, entry, cache, mark, cur, ansVer,
                   ticks, ext, orphaned, failedIn, removed, hd, ver, upgrades, kills, fails>>

\* One extract request: a new process of the installed extractor version.
Spawn(p) ==
    /\ pc[p] = "work"
    /\ todo[p] /= {}
    /\ p = "drain" => ticks <= Budget
    /\ \E b \in todo[p] : cur' = [cur EXCEPT ![p] = b]
    /\ ansVer' = [ansVer EXCEPT ![p] = ver]
    /\ ext' = [ext EXCEPT ![p] = TRUE]
    /\ ticks' = IF p = "drain" THEN ticks + 1 ELSE ticks
    /\ pc' = [pc EXCEPT ![p] = "extract"]
    /\ UNCHANGED <<appended, openQ, sealed, pos, entry, cache, mark, todo, probe,
                   orphaned, failedIn, removed, hd, ver, upgrades, kills, fails>>

\* The extractor process ends: a failure (no entry, one log line), or an
\* answer to write.
Answer(p) ==
    /\ pc[p] = "extract"
    /\ ext' = [ext EXCEPT ![p] = FALSE]
    /\ LET b == cur[p]
           f == probe[p]
       IN \/ /\ b \in Bad \/ fails < MaxFail
             /\ fails' = IF b \in Bad THEN fails ELSE fails + 1
             /\ todo' = [todo EXCEPT ![p] = @ \ {b}]
             /\ cur' = [cur EXCEPT ![p] = 0]
             /\ mark' = IF FixMark THEN [mark EXCEPT ![f] = @ \cup {b}] ELSE mark
             /\ failedIn' = IF p = "drain" THEN AddFail(b) ELSE failedIn
             /\ pc' = [pc EXCEPT ![p] = "work"]
             /\ UNCHANGED <<probe, pos, ticks, hd>>
          \/ /\ b \notin Bad
             /\ IF FixVersion /\ ansVer[p] /= f
                   THEN \* Transient: the process exits, the line stays.
                        /\ pc' = [pc EXCEPT ![p] = IF p = "drain" THEN "idle" ELSE "end"]
                        /\ todo' = [todo EXCEPT ![p] = {}]
                        /\ cur' = [cur EXCEPT ![p] = 0]
                        /\ probe' = [probe EXCEPT ![p] = 0]
                        /\ pos' = IF p = "drain" THEN 0 ELSE pos
                        /\ ticks' = IF p = "drain" THEN 0 ELSE ticks
                        /\ hd' = IF p = "drain" THEN 0 ELSE hd
                   ELSE /\ pc' = [pc EXCEPT ![p] = "write"]
                        /\ UNCHANGED <<todo, cur, probe, pos, ticks, hd>>
             /\ UNCHANGED <<mark, failedIn, fails>>
    /\ UNCHANGED <<appended, openQ, sealed, entry, cache, ansVer, orphaned, removed,
                   ver, upgrades, kills>>

\* Temp file, fsync, rename_noreplace (D1). EEXIST counts as done.
Write(p) ==
    /\ pc[p] = "write"
    /\ LET b == cur[p]
           f == probe[p]
           v == ansVer[p]
       IN \E new \in (IF FixExcl THEN {Val(p, v)} ELSE {Val(p, v), BadVal(v)}) :
             entry' = IF entry[f][b] = None \/ Replace
                         THEN [entry EXCEPT ![f][b] = new]
                         ELSE entry
    /\ todo' = [todo EXCEPT ![p] = @ \ {cur[p]}]
    /\ cur' = [cur EXCEPT ![p] = 0]
    /\ pc' = [pc EXCEPT ![p] = "work"]
    /\ UNCHANGED <<appended, openQ, sealed, pos, cache, mark, probe, ansVer, ticks,
                   ext, orphaned, failedIn, removed, hd, ver, upgrades, kills, fails>>

\* The line is done; after the last line, drain step 5 unlinks the sealed
\* file. The child then exits (the next child seals again).
LineEnd ==
    /\ pc["drain"] = "work"
    /\ todo["drain"] = {}
    /\ IF pos < Len(sealed)
          THEN /\ pos' = pos + 1
               /\ pc' = [pc EXCEPT !["drain"] = "line"]
               /\ UNCHANGED <<sealed, removed, probe, ticks, hd>>
          ELSE /\ removed' = removed \cup Range(sealed)
               /\ sealed' = <<>>
               /\ pos' = 0
               /\ pc' = [pc EXCEPT !["drain"] = "idle"]
               /\ probe' = [probe EXCEPT !["drain"] = 0]
               /\ ticks' = 0
               /\ hd' = 0
    /\ UNCHANGED <<appended, openQ, entry, cache, mark, todo, cur, ansVer, ext,
                   orphaned, failedIn, ver, upgrades, kills, fails>>

MEnd ==
    /\ pc["manual"] = "work"
    /\ todo["manual"] = {}
    /\ pc' = [pc EXCEPT !["manual"] = "end"]
    /\ UNCHANGED <<appended, openQ, sealed, pos, entry, cache, mark, todo, cur, probe,
                   ansVer, ticks, ext, orphaned, failedIn, removed, hd, ver, upgrades, kills, fails>>

\* The supervisor ends the process group of the drain child. A temp file
\* is lost; the sealed file stays. Without FixTree, a running extractor is
\* in another process group and outlives the child.
KillEffect ==
    /\ pc' = [pc EXCEPT !["drain"] = "idle"]
    /\ todo' = [todo EXCEPT !["drain"] = {}]
    /\ cur' = [cur EXCEPT !["drain"] = 0]
    /\ probe' = [probe EXCEPT !["drain"] = 0]
    /\ pos' = 0
    /\ ticks' = 0
    /\ hd' = 0
    /\ ext' = [ext EXCEPT !["drain"] = FALSE]
    /\ orphaned' = (orphaned \/ (ext["drain"] /\ ~FixTree))
    /\ sealed' = IF UnlinkFirst THEN <<>> ELSE sealed

\* The deadline (D10): only after `Budget` complete tries. Not bounded.
DeadlineKill ==
    /\ pc["drain"] \in Running
    /\ ticks >= Budget
    /\ pc["drain"] \in {"extract", "write"} => ticks > Budget
    /\ KillEffect
    /\ UNCHANGED <<appended, openQ, entry, cache, mark, ansVer, failedIn, removed,
                   ver, upgrades, kills, fails>>

\* watch --stop, a crash: at any point, bounded.
Kill ==
    /\ pc["drain"] \in Running
    /\ kills < MaxKill
    /\ kills' = kills + 1
    /\ KillEffect
    /\ UNCHANGED <<appended, openQ, entry, cache, mark, ansVer, failedIn, removed,
                   ver, upgrades, fails>>

\* The server loads a valid entry that it has not cached; never reloads.
Read(f, b) ==
    /\ cache[f][b] = None
    /\ Valid(entry[f][b])
    /\ cache' = [cache EXCEPT ![f][b] = entry[f][b]]
    /\ UNCHANGED <<appended, openQ, sealed, pos, entry, mark, pc, todo, cur, probe,
                   ansVer, ticks, ext, orphaned, failedIn, removed, hd, ver, upgrades, kills, fails>>

DrainStep == DStart \/ LineStart \/ Spawn("drain") \/ Answer("drain") \/ Write("drain") \/ LineEnd
ManualStep == MStart \/ Spawn("manual") \/ Answer("manual") \/ Write("manual") \/ MEnd

Done ==
    /\ appended = NL /\ openQ = <<>> /\ sealed = <<>>
    /\ pc["drain"] = "idle" /\ pc["manual"] = "end"
    /\ UNCHANGED vars

Next ==
    \/ HookAppend \/ Upgrade \/ DrainStep \/ ManualStep \/ DeadlineKill \/ Kill
    \/ (\E f \in Vers, b \in Blobs : Read(f, b))
    \/ Done

Spec == Init /\ [][Next]_vars
        /\ WF_vars(HookAppend) /\ WF_vars(DrainStep) /\ WF_vars(ManualStep)
        /\ WF_vars(DeadlineKill)

EntryVals == {None} \cup {Val(p, v) : p \in Procs, v \in Vers} \cup {BadVal(v) : v \in Vers}

TypeOK ==
    /\ appended \in 0..NL
    /\ entry \in [Vers -> [Blobs -> EntryVals]]
    /\ cache \in [Vers -> [Blobs -> EntryVals]]
    /\ mark \in [Vers -> SUBSET Blobs]
    /\ pc \in [Procs -> {"idle", "line", "work", "extract", "write", "end"}]
    /\ ticks \in 0..(Budget + 1)
    /\ hd \in 0..NL
    /\ kills \in 0..MaxKill /\ fails \in 0..MaxFail /\ upgrades \in 0..MaxUpgrade

\* S1: the server cache never holds a value that the store does not hold.
CacheExact == \A f \in Vers, b \in Blobs : cache[f][b] /= None => cache[f][b] = entry[f][b]

\* S2: a line leaves the queue only after each of its documents was
\* written, failed in its last run, or carries a failure marker.
Covered(l, b) ==
    \/ \E f \in Vers : entry[f][b] /= None
    \/ b \in failedIn[l]
    \/ FixMark /\ \E f \in Vers : b \in mark[f]
LineDoneCovered == \A l \in removed : \A b \in Docs(l) : Covered(l, b)

\* S3: an entry never changes once it exists.
EntryStable == [][\A f \in Vers, b \in Blobs : entry[f][b] /= None => entry'[f][b] = entry[f][b]]_vars

\* S4: the fingerprint of an entry names the extractor version that wrote it.
FpTruthful == \A f \in Vers, b \in Blobs : entry[f][b] /= None => entry[f][b][2] = f

\* S5: no extractor process outlives the drain child that started it.
NoOrphan == ~orphaned

\* S6 (FixHead): a drain child reads a HEAD that covers each line that it
\* holds, so a trigger line never stands for a newer tree than it reads.
HeadCovers == FixHead /\ hd > 0 => \A i \in DOMAIN sealed : sealed[i] <= hd

\* L1: every appended line leaves the queue, under unbounded deadline kills.
Drained == <>[](appended = NL /\ openQ = <<>> /\ sealed = <<>>)

\* L2: with no transient failure, every good document of the last commit
\* gets a valid entry under some fingerprint.
AllWritten == <>[](fails = 0 => \A b \in Docs(NL) \ Bad : \E f \in Vers : Valid(entry[f][b]))
=============================================================================
