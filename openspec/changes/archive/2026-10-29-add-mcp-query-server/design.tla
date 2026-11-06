------------------------------ MODULE design ------------------------------
(***************************************************************************)
(* add-mcp-query-server, design revision 2: view resolution (D3), the     *)
(* working overlay acceptance (D4), the shared index-store slot with its  *)
(* compare-and-set advance (D5, D8), and async requests with cancellation *)
(* (D15).                                                                  *)
(*                                                                         *)
(* Abstraction:                                                            *)
(*  - Source commits c0 <- c1 and c0 <- c2 (c1, c2 are siblings). GC[c] is *)
(*    the graph commit of source commit c; g1 and g2 are children of g0.  *)
(*    Fold[g] is a set of abstract rows; Delta[g] = (rem, add) from g0.   *)
(*    Delta[g1] only adds "b", so it also passes validation on the wrong  *)
(*    pre-state Fold[g2]: the validator alone is no compare-and-set.       *)
(*  - tag[c] is refs/tags/src/<c>: create-only, c0 tagged at Init. A move  *)
(*    of HEAD (commit, checkout, reset, update-ref) needs no hook; the     *)
(*    hook/sync repairs (tag, stale WORKING delete, graph HEAD move) are   *)
(*    separate fair system steps. graphHead is the graph worktree HEAD.    *)
(*  - file is deltas/WORKING.jsonl: base (base_source_sha), parent         *)
(*    (parent_graph_rev), gen (edit generation it reflects), ino (inode).  *)
(*    The watcher computes outside the lock and writes with a HEAD recheck *)
(*    (v1 D12). Its tmp file takes the free inode: inodes alternate.      *)
(*    UWKill (kill -9) keeps the file; UWStop deletes it.                  *)
(*  - alive: a live watcher holds watch.lock and has watch.sock bound, so  *)
(*    the D4 connect probe succeeds exactly when alive.                    *)
(*  - Requests are Servers x Lanes: one server runs several tool calls at  *)
(*    once (D15). The lanes of one server share one W cache and one       *)
(*    in-process advance mutex (tokio Mutex, FIFO: strong fairness).       *)
(*    A request resolves the view in separate steps (HEAD, tag or          *)
(*    fallback, WORKING, probe), runs the D8 advance, opens one read       *)
(*    snapshot, then applies the D4 acceptance and answers.               *)
(*  - Store: one slot. A write transaction is Begin (slot lock, CAS read)  *)
(*    then Commit (publish). UCancel between them drops the transaction: a *)
(*    rollback (D15). A read transaction is one atomic snapshot that also  *)
(*    holds rev() (WAL snapshot / REPEATABLE READ).                        *)
(*  - The D4.5 validator of W is adversarial: it never rejects, so only    *)
(*    the header and view guards keep W consistent.                        *)
(*  - User actions (HEAD moves, edits, watcher start/stop/kill, request    *)
(*    cancels) share the budget MaxUser. Then the environment is quiet and *)
(*    ServesCurrent must hold.                                             *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS
    Servers, Lanes,     \* requests = Servers \X Lanes
    MaxUser, MaxGen,
    Watcher,            \* model the watcher and WORKING.jsonl
    TrackServed,        \* keep the last answer per request (for liveness)
    \* Guards: FALSE keeps the guard (design), TRUE is the mutant.
    UseGraphHead,       \* D3: select the fold by the graph worktree HEAD
    NoExactCheck,       \* D4.1: accept W while exact = FALSE
    NoBaseCheck,        \* D4.4: accept W without base_source_sha = h
    NoProbe,            \* D4.3: accept W without a live watcher
    IdentityCache,      \* D4: reuse the decoded W while (dev, ino, size, mtime) is equal
    ServerRepairsTag,   \* D2 discarded alternative: the server writes the missing tag
    NoCAS,              \* D5: advance without the compare-and-set on `from`
    NoRevCheck,         \* (not in D3/D4/D8 as drafted) answer from a read txn whose rev() /= G
    LockAbsentRow,      \* D5 Postgres: SELECT ... FOR UPDATE locks nothing while the slot row is absent
    \* Recommended extra guard.
    ParentCheck         \* also require W.parent_graph_rev = G

Reqs      == Servers \X Lanes
None      == "none"
NoReq     == <<None, 0>>
Commits   == {"c0", "c1", "c2"}
SrcParent == [c \in Commits |-> IF c = "c0" THEN None ELSE "c0"]
GC        == [c \in Commits |-> IF c = "c0" THEN "g0" ELSE IF c = "c1" THEN "g1" ELSE "g2"]
GCommits  == {"g0", "g1", "g2"}
GParent   == [g \in GCommits |-> IF g = "g0" THEN None ELSE "g0"]
Delta     == [g \in GCommits |->
                IF g = "g0" THEN [rem |-> {}, add |-> {"a"}]
                ELSE IF g = "g1" THEN [rem |-> {}, add |-> {"b"}]
                ELSE [rem |-> {"a"}, add |-> {"c"}]]
Apply(rows, d) == (rows \ d.rem) \cup d.add
\* graph::fold::validate: removes present, adds absent after the removes.
Valid(rows, d) == d.rem \subseteq rows /\ d.add \cap (rows \ d.rem) = {}
Fold == [g \in GCommits |-> IF g = "g0" THEN Delta["g0"].add ELSE Apply(Delta["g0"].add, Delta[g])]

NoFile    == [base |-> None, parent |-> None, gen |-> 0, ino |-> 0]
NoCyc     == [h0 |-> None, parent |-> None, gen |-> 0]
NoCache   == [ino |-> 0, w |-> NoFile]
EmptySlot == [rev |-> None, rows |-> {}]
NoTxn     == [vis |-> {}, locked |-> FALSE]
NoServed  == [h |-> None, G |-> None, ex |-> FALSE, ap |-> FALSE, wgen |-> 0, cons |-> TRUE]

RECURSIVE Nearest(_, _)
\* Nearest first-parent commit with a tag (c0 is always tagged).
Nearest(t, c) == IF t[c] /= None THEN c ELSE Nearest(t, SrcParent[c])
StrictAnc(c)  == IF c = "c0" THEN {} ELSE {"c0"}

VARIABLES
    head, tag, graphHead, file, wtGen, alive, wcyc, budget,   \* environment
    slot, rowExists, wlock,                                  \* index store
    pc, vh, vG, vex, wsn, live, R, tries, snap, txn, served,  \* per request
    cache, mtx                                               \* per server

envVars   == <<head, tag, graphHead, file, wtGen, alive, wcyc, budget>>
graphVars == <<head, tag, graphHead, file>>
storeVars == <<slot, rowExists, wlock>>
reqVars   == <<pc, vh, vG, vex, wsn, live, R, tries, snap, txn, served>>
srvVars   == <<cache, mtx>>
vars      == <<envVars, storeVars, reqVars, srvVars>>

Sym == Permutations(Servers)

Init ==
    /\ head = "c0"
    /\ tag = [c \in Commits |-> IF c = "c0" THEN "g0" ELSE None]
    /\ graphHead = "g0" /\ file = NoFile /\ wtGen = 0 /\ alive = FALSE
    /\ wcyc = NoCyc /\ budget = MaxUser
    /\ slot = EmptySlot /\ rowExists = FALSE /\ wlock = NoReq
    /\ pc = [r \in Reqs |-> "idle"] /\ vh = [r \in Reqs |-> None]
    /\ vG = [r \in Reqs |-> None] /\ vex = [r \in Reqs |-> FALSE]
    /\ wsn = [r \in Reqs |-> NoFile] /\ live = [r \in Reqs |-> FALSE]
    /\ R = [r \in Reqs |-> None] /\ tries = [r \in Reqs |-> 0]
    /\ snap = [r \in Reqs |-> EmptySlot] /\ txn = [r \in Reqs |-> NoTxn]
    /\ served = [r \in Reqs |-> NoServed]
    /\ cache = [s \in Servers |-> NoCache] /\ mtx = [s \in Servers |-> NoReq]

-----------------------------------------------------------------------------
(* Environment: user actions (budgeted).                                   *)

Use == budget > 0 /\ budget' = budget - 1

UMove   == /\ Use /\ \E c \in Commits \ {head} : head' = c
           /\ UNCHANGED <<tag, graphHead, file, wtGen, alive, wcyc, storeVars, reqVars, srvVars>>
UEdit   == /\ Watcher /\ wtGen < MaxGen /\ Use /\ wtGen' = wtGen + 1
           /\ UNCHANGED <<head, tag, graphHead, file, alive, wcyc, storeVars, reqVars, srvVars>>
UWStart == /\ Watcher /\ ~alive /\ Use /\ alive' = TRUE /\ wcyc' = NoCyc
           /\ UNCHANGED <<head, tag, graphHead, file, wtGen, storeVars, reqVars, srvVars>>
UWStop  == /\ alive /\ Use /\ alive' = FALSE /\ wcyc' = NoCyc /\ file' = NoFile
           /\ UNCHANGED <<head, tag, graphHead, wtGen, storeVars, reqVars, srvVars>>
UWKill  == /\ alive /\ Use /\ alive' = FALSE /\ wcyc' = NoCyc
           /\ UNCHANGED <<head, tag, graphHead, file, wtGen, storeVars, reqVars, srvVars>>

(* Environment: hook / sync / watcher steps (fair, unbudgeted).            *)

HookTag      == /\ tag[head] = None /\ tag' = [tag EXCEPT ![head] = GC[head]]
                /\ UNCHANGED <<head, graphHead, file, wtGen, alive, wcyc, budget, storeVars, reqVars, srvVars>>
HookDelStale == /\ file /= NoFile /\ file.base /= head /\ file' = NoFile
                /\ UNCHANGED <<head, tag, graphHead, wtGen, alive, wcyc, budget, storeVars, reqVars, srvVars>>
HookMoveHead == /\ tag[head] /= None /\ graphHead /= tag[head] /\ graphHead' = tag[head]
                /\ UNCHANGED <<head, tag, file, wtGen, alive, wcyc, budget, storeVars, reqVars, srvVars>>
WCompute     == /\ alive /\ wcyc = NoCyc /\ tag[head] /= None
                /\ ~(file.base = head /\ file.gen = wtGen)
                /\ wcyc' = [h0 |-> head, parent |-> tag[head], gen |-> wtGen]
                /\ UNCHANGED <<head, tag, graphHead, file, wtGen, alive, budget, storeVars, reqVars, srvVars>>
NewIno       == IF file = NoFile THEN {1, 2} ELSE {3 - file.ino}
WWrite       == /\ alive /\ wcyc /= NoCyc /\ wcyc' = NoCyc
                /\ IF head = wcyc.h0
                   THEN \E i \in NewIno :
                          file' = [base |-> wcyc.h0, parent |-> wcyc.parent, gen |-> wcyc.gen, ino |-> i]
                   ELSE UNCHANGED file
                /\ UNCHANGED <<head, tag, graphHead, wtGen, alive, budget, storeVars, reqVars, srvVars>>

-----------------------------------------------------------------------------
(* Requests.                                                               *)

Goto(r, p) == pc' = [pc EXCEPT ![r] = p]
\* Leave the advance section: release the in-process mutex on read or busy.
Leave(r, p) == /\ Goto(r, p)
               /\ mtx' = IF p \in {"read", "busy"} /\ mtx[r[1]] = r
                         THEN [mtx EXCEPT ![r[1]] = NoReq] ELSE mtx
Clear(r) ==
    /\ pc' = [pc EXCEPT ![r] = "idle"]
    /\ vh' = [vh EXCEPT ![r] = None] /\ vG' = [vG EXCEPT ![r] = None]
    /\ vex' = [vex EXCEPT ![r] = FALSE] /\ wsn' = [wsn EXCEPT ![r] = NoFile]
    /\ live' = [live EXCEPT ![r] = FALSE] /\ R' = [R EXCEPT ![r] = None]
    /\ tries' = [tries EXCEPT ![r] = 0] /\ snap' = [snap EXCEPT ![r] = EmptySlot]
    /\ txn' = [txn EXCEPT ![r] = NoTxn]

\* D3.1: read the source HEAD.
QBegin(r) == /\ pc[r] = "idle" /\ Goto(r, "tag") /\ vh' = [vh EXCEPT ![r] = head]
             /\ UNCHANGED <<envVars, storeVars, vG, vex, wsn, live, R, tries, snap, txn, served, srvVars>>

\* D3.2-3: accepted tag of h, else the nearest tagged first-parent ancestor.
QTag(r) ==
    /\ pc[r] = "tag" /\ Goto(r, "work")
    /\ LET h == vh[r] IN
       CASE UseGraphHead ->
              vG' = [vG EXCEPT ![r] = graphHead] /\ vex' = [vex EXCEPT ![r] = TRUE] /\ UNCHANGED tag
         [] tag[h] /= None ->
              vG' = [vG EXCEPT ![r] = tag[h]] /\ vex' = [vex EXCEPT ![r] = TRUE] /\ UNCHANGED tag
         [] ServerRepairsTag ->
              /\ tag' = [tag EXCEPT ![h] = GC[h]]
              /\ vG' = [vG EXCEPT ![r] = GC[h]] /\ vex' = [vex EXCEPT ![r] = TRUE]
         [] OTHER ->
              vG' = [vG EXCEPT ![r] = tag[Nearest(tag, h)]] /\ vex' = [vex EXCEPT ![r] = FALSE] /\ UNCHANGED tag
    /\ UNCHANGED <<head, graphHead, file, wtGen, alive, wcyc, budget, storeVars,
                   vh, wsn, live, R, tries, snap, txn, served, srvVars>>

\* D4.1-2: read WORKING (one open + fstat), through the shared identity cache.
QWork(r) ==
    /\ pc[r] = "work" /\ Goto(r, "probe")
    /\ LET s == r[1] IN
       IF ~(NoExactCheck \/ vex[r]) THEN UNCHANGED <<wsn, cache>>
       ELSE IF IdentityCache /\ file /= NoFile /\ cache[s].ino = file.ino
            THEN wsn' = [wsn EXCEPT ![r] = cache[s].w] /\ UNCHANGED cache
            ELSE /\ wsn' = [wsn EXCEPT ![r] = file]
                 /\ cache' = IF IdentityCache /\ file /= NoFile
                             THEN [cache EXCEPT ![s] = [ino |-> file.ino, w |-> file]]
                             ELSE cache
    /\ UNCHANGED <<envVars, storeVars, vh, vG, vex, live, R, tries, snap, txn, served, mtx>>

\* D4.3: connect probe on watch.sock.
QProbe(r) == /\ pc[r] = "probe" /\ Goto(r, "adv") /\ live' = [live EXCEPT ![r] = alive]
             /\ UNCHANGED <<envVars, storeVars, vh, vG, vex, wsn, R, tries, snap, txn, served, srvVars>>

\* D8.1-3 under the in-process mutex (D15): read rev(), pick advance or reset.
QAdv(r) ==
    /\ pc[r] = "adv"
    /\ mtx[r[1]] \in {NoReq, r}
    /\ R' = [R EXCEPT ![r] = slot.rev]
    /\ LET nxt == IF slot.rev = vG[r] THEN "read"
                  ELSE IF slot.rev /= None /\ GParent[vG[r]] = slot.rev THEN "advb"
                  ELSE "rstb"
       IN /\ Goto(r, nxt)
          /\ mtx' = [mtx EXCEPT ![r[1]] = IF nxt = "read" THEN NoReq ELSE r]
    /\ UNCHANGED <<envVars, storeVars, vh, vG, vex, wsn, live, tries, snap, txn, served, cache>>

Locks == rowExists \/ ~LockAbsentRow

\* store::advance, begin: slot lock, CAS on `from`, validate the delta.
QAdvBegin(r) ==
    /\ pc[r] = "advb"
    /\ Locks => wlock = NoReq
    /\ IF NoCAS \/ slot.rev = R[r]
       THEN IF Valid(slot.rows, Delta[vG[r]])
            THEN /\ wlock' = IF Locks THEN r ELSE wlock
                 /\ txn' = [txn EXCEPT ![r] = [vis |-> slot.rows, locked |-> Locks]]
                 /\ Goto(r, "advc") /\ UNCHANGED <<tries, mtx>>
            ELSE \* D8.5: rollback, then reset from a fresh fold
                 /\ Goto(r, "rstb") /\ UNCHANGED <<wlock, txn, tries, mtx>>
       ELSE \* Moved(R'): rollback; D8.4
            /\ UNCHANGED <<wlock, txn>>
            /\ IF tries[r] = 0
               THEN Goto(r, "adv") /\ tries' = [tries EXCEPT ![r] = 1] /\ UNCHANGED mtx
               ELSE Leave(r, IF slot.rev = vG[r] THEN "read" ELSE "busy") /\ UNCHANGED tries
    /\ UNCHANGED <<envVars, slot, rowExists, vh, vG, vex, wsn, live, R, snap, served, cache>>

QAdvCommit(r) ==
    /\ pc[r] = "advc"
    /\ slot' = [rev |-> vG[r], rows |-> Apply(slot.rows, Delta[vG[r]])]
    /\ rowExists' = TRUE
    /\ wlock' = IF wlock = r THEN NoReq ELSE wlock
    /\ txn' = [txn EXCEPT ![r] = NoTxn]
    /\ Leave(r, "read")
    /\ UNCHANGED <<envVars, vh, vG, vex, wsn, live, R, tries, snap, served, cache>>

\* store::reset, begin: the cold fold ran before; clear the visible rows.
QRstBegin(r) ==
    /\ pc[r] = "rstb"
    /\ Locks => wlock = NoReq
    /\ wlock' = IF Locks THEN r ELSE wlock
    /\ txn' = [txn EXCEPT ![r] = [vis |-> slot.rows, locked |-> Locks]]
    /\ Goto(r, "rstc")
    /\ UNCHANGED <<envVars, slot, rowExists, vh, vG, vex, wsn, live, R, tries, snap, served, srvVars>>

QRstCommit(r) ==
    /\ pc[r] = "rstc"
    /\ slot' = [rev |-> vG[r], rows |-> (slot.rows \ txn[r].vis) \cup Fold[vG[r]]]
    /\ rowExists' = TRUE
    /\ wlock' = IF wlock = r THEN NoReq ELSE wlock
    /\ txn' = [txn EXCEPT ![r] = NoTxn]
    /\ Leave(r, "read")
    /\ UNCHANGED <<envVars, vh, vG, vex, wsn, live, R, tries, snap, served, cache>>

\* Open the read transaction; the fix: its rev() must be G.
QRead(r) ==
    /\ pc[r] = "read"
    /\ snap' = [snap EXCEPT ![r] = slot]
    /\ IF NoRevCheck \/ slot.rev = vG[r]
       THEN Goto(r, "serve") /\ UNCHANGED tries
       ELSE IF tries[r] = 0
            THEN Goto(r, "adv") /\ tries' = [tries EXCEPT ![r] = 1]
            ELSE Goto(r, "busy") /\ UNCHANGED tries
    /\ UNCHANGED <<envVars, storeVars, vh, vG, vex, wsn, live, R, txn, served, srvVars>>

\* D4 acceptance of the W snapshot (the validator D4.5 never rejects here).
Accepted(r) ==
    LET w == wsn[r] IN
    /\ NoExactCheck \/ vex[r]
    /\ w /= NoFile
    /\ NoProbe \/ live[r]
    /\ NoBaseCheck \/ w.base = vh[r]
    /\ ~ParentCheck \/ w.parent = vG[r]

\* The answer is the graph of one real state (D3 consistency claim).
Cons(r) ==
    /\ snap[r].rows = Fold[vG[r]]
    /\ vex[r] => vG[r] = tag[vh[r]]
    /\ ~vex[r] => \E a \in StrictAnc(vh[r]) : vG[r] = tag[a]
    /\ Accepted(r) => (wsn[r].base = vh[r] /\ wsn[r].parent = vG[r])

QServe(r) ==
    /\ pc[r] = "serve"
    /\ served' = IF TrackServed
                 THEN [served EXCEPT ![r] = [h |-> vh[r], G |-> vG[r], ex |-> vex[r],
                                             ap |-> Accepted(r),
                                             wgen |-> IF Accepted(r) THEN wsn[r].gen ELSE 0,
                                             cons |-> Cons(r)]]
                 ELSE served
    /\ Clear(r)
    /\ UNCHANGED <<envVars, storeVars, srvVars>>

\* D8.4 "index busy; retry": a tool error, no answer.
QBusy(r) == /\ pc[r] = "busy" /\ Clear(r) /\ UNCHANGED <<envVars, storeVars, served, srvVars>>

\* Client cancel or the 60 s deadline: the future is dropped (D15).
UCancel(r) ==
    /\ pc[r] /= "idle" /\ Use
    /\ wlock' = IF wlock = r THEN NoReq ELSE wlock
    /\ mtx' = IF mtx[r[1]] = r THEN [mtx EXCEPT ![r[1]] = NoReq] ELSE mtx
    /\ Clear(r)
    /\ UNCHANGED <<head, tag, graphHead, file, wtGen, alive, wcyc, slot, rowExists, served, cache>>

QStep(r) == QBegin(r) \/ QTag(r) \/ QWork(r) \/ QProbe(r) \/ QAdv(r) \/ QAdvBegin(r)
            \/ QAdvCommit(r) \/ QRstBegin(r) \/ QRstCommit(r) \/ QRead(r) \/ QServe(r) \/ QBusy(r)

User == UMove \/ UEdit \/ UWStart \/ UWStop \/ UWKill \/ \E r \in Reqs : UCancel(r)
Sys  == HookTag \/ HookDelStale \/ HookMoveHead \/ WCompute \/ WWrite

Next == User \/ Sys \/ \E r \in Reqs : QStep(r)

Fairness ==
    /\ WF_vars(HookTag) /\ WF_vars(HookDelStale) /\ WF_vars(HookMoveHead)
    /\ WF_vars(WCompute) /\ WF_vars(WWrite)
    /\ \A r \in Reqs : SF_vars(QStep(r))

Spec     == Init /\ [][Next]_vars
FairSpec == Spec /\ Fairness

-----------------------------------------------------------------------------
(* Properties.                                                             *)

TypeOK ==
    /\ head \in Commits /\ graphHead \in GCommits /\ budget \in 0..MaxUser
    /\ \A c \in Commits : tag[c] \in {None, GC[c]}
    /\ slot.rev \in GCommits \cup {None}
    /\ \A r \in Reqs : pc[r] \in {"idle", "tag", "work", "probe", "adv", "advb", "advc",
                                  "rstb", "rstc", "read", "serve", "busy"}

\* A request about to answer serves one consistent view (D3).
ServedConsistent == \A r \in Reqs : pc[r] = "serve" => Cons(r)

\* A slot at revision G holds Fold(G) (D5, D8).
SlotIsFold == slot.rev /= None => slot.rows = Fold[slot.rev]

\* Server steps never change tags, HEADs, or WORKING.jsonl (D2).
NoGraphWrites == [][\A r \in Reqs : QStep(r) => UNCHANGED graphVars]_vars

\* After the user stops: each request answers the exact current HEAD, the
\* current W when a watcher is live, and no W when none is live.
Good(r) ==
    LET v == served[r] IN
    /\ v.h = head /\ v.ex /\ v.G = tag[head] /\ v.cons
    /\ alive => (v.ap /\ v.wgen = wtGen)
    /\ ~alive => ~v.ap
ServesCurrent == <>[](\A r \in Reqs : Good(r))
=============================================================================
