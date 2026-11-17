---------------------------- MODULE design ----------------------------
(***************************************************************************)
(* Design review of add-uninstall-command D2, D5, D6 (task 1.2).           *)
(*                                                                         *)
(* design.md D11 says "one sequential process". It is not alone: a git     *)
(* command that started before the hook step runs `giraph hook`, and its   *)
(* worker (`sync::run`) writes the graph repository and the notes ref      *)
(* under the graph lock. git waits for post-commit, post-merge,            *)
(* post-rewrite, and post-checkout, so a worker is in flight while a       *)
(* commit, merge, rebase, or checkout runs in any worktree.                *)
(*                                                                         *)
(* Abstraction:                                                            *)
(*  - hooks: the giraph line is in the hook files. A worker starts only    *)
(*    while it is there (git reads the hook file at the start).            *)
(*  - A worker reads the key and the graph marker once (marker::open),     *)
(*    then waits for the graph lock, then writes under it: tags, HEAD, and *)
(*    the note (`write_note`). Today it does not read the key again under  *)
(*    the lock.                                                            *)
(*  - GraphLock::acquire opens `<graph>/giraph.lock` with create(true). In *)
(*    a half-deleted graph directory, this and the git writes put files    *)
(*    back (dirty); the rest of remove_dir_all then fails.                 *)
(*  - remove_dir_all is not atomic: ok -> partial -> gone. It can fail in  *)
(*    the middle (RmFail: Windows open file, read-only object file).       *)
(*  - The user can run the command again (MaxRuns).                        *)
(*  - The watcher is out of scope: act step 1 stops it, and nothing        *)
(*    restarts it.                                                         *)
(*                                                                         *)
(* Fix = FALSE: design.md as written (D2 act order: watchers, hooks,       *)
(* notes, graph lock + check + release + remove_dir_all, unset key).       *)
(* Fix = TRUE: the proposed design:                                        *)
(*   1. Take the graph lock after the watcher stop, and hold it over the   *)
(*      hook step, the notes step, the graph check, the rename, and the    *)
(*      unset of the key.                                                  *)
(*   2. Rename <graph> to a tombstone name, and write the tombstone path   *)
(*      to <common dir>/giraph/uninstall-pending, under the lock.          *)
(*   3. After the release, delete the tombstone, then the record. A later  *)
(*      run that finds the record resumes the delete with no graph check.  *)
(*   4. sync::run reads giraph.graphRepo again under the graph lock and    *)
(*      does nothing when the key is gone or names another path.          *)
(* Late = TRUE (with Fix): the folded design (design.md D5). The record    *)
(* and the unset stay under the lock, but the rename runs after the        *)
(* release, because the lock file is inside <graph> and Windows does not   *)
(* rename a directory that holds an open file. The rename can fail         *)
(* (injected failure); a later run finds the record and resumes the        *)
(* rename and the delete with no graph check.                              *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS Workers, Fix, Late, DeleteGraph, DeleteNotes, MaxRuns, MaxFails

VARIABLES
    hooks,    \* the giraph line is in the hook files
    key,      \* giraph.graphRepo is set
    graph,    \* the graph directory at the key path: "ok", "partial", "gone"
    tomb,     \* Fix only: the tombstone directory: "none", "full", "partial"
    pending,  \* Fix only: the uninstall-pending record exists
    notes,    \* refs/notes/codegraph exists
    dirty,    \* a write went into a half-deleted graph directory
    lock,     \* holder of the graph lock: "free", "u", or a worker
    upc,      \* the uninstall process
    runs,     \* runs started
    fails,    \* injected delete failures
    wpc       \* wpc[w]: "none", "read", "wait", "locked", "done"

vars == <<hooks, key, graph, tomb, pending, notes, dirty, lock, upc, runs, fails, wpc>>

UPcs == {"idle", "plan", "stop", "lock", "hooks", "notes", "glock", "check",
         "rename", "rename2", "unset", "release", "rmdir", "rmdir2", "unpend", "done", "failed"}

TypeOK ==
    /\ hooks \in BOOLEAN /\ key \in BOOLEAN /\ notes \in BOOLEAN
    /\ graph \in {"ok", "partial", "gone"}
    /\ tomb \in {"none", "full", "partial"}
    /\ pending \in BOOLEAN /\ dirty \in BOOLEAN
    /\ lock \in {"free", "u"} \cup Workers
    /\ upc \in UPcs
    /\ runs \in 0..MaxRuns /\ fails \in 0..MaxFails
    /\ wpc \in [Workers -> {"none", "read", "wait", "locked", "done"}]

(* After `giraph init`: the key, the graph repository, the notes, hooks.   *)
Init ==
    /\ hooks = TRUE /\ key = TRUE /\ graph = "ok" /\ notes = TRUE
    /\ tomb = "none" /\ pending = FALSE /\ dirty = FALSE
    /\ lock = "free"
    /\ upc = "idle" /\ runs = 0 /\ fails = 0
    /\ wpc = [w \in Workers |-> "none"]

----------------------------------------------------------------------------
(* The user starts a run: the first one, or again after "done" or "failed". *)
Start ==
    /\ upc \in {"idle", "done", "failed"}
    /\ runs < MaxRuns
    /\ upc' = "plan"
    /\ runs' = runs + 1
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, lock, fails, wpc>>

(* D2 plan: reads only. With --delete-graph and a set key, the graph check  *)
(* (D5) must pass, else a refusal with no change. Fix: a pending record      *)
(* means a passed check and a rename happened; resume the delete.            *)
Plan ==
    /\ upc = "plan"
    /\ IF Fix /\ pending
       THEN upc' = IF graph = "ok" THEN "rename2" ELSE "rmdir"
       ELSE IF DeleteGraph /\ key /\ graph # "ok"
       THEN upc' = "failed"
       ELSE upc' = "stop"
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, lock, runs, fails, wpc>>

(* Act step 1, the watcher stop. Not modelled further.                     *)
Stop ==
    /\ upc = "stop"
    /\ upc' = IF Fix THEN "lock" ELSE "hooks"
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, lock, runs, fails, wpc>>

(* Fix step 1: the graph lock over the steps below. A missing graph        *)
(* repository (no key) needs no lock.                                      *)
ULock ==
    /\ upc = "lock"
    /\ IF key /\ graph = "ok"
       THEN /\ lock = "free"
            /\ lock' = "u"
       ELSE UNCHANGED lock
    /\ upc' = "hooks"
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, runs, fails, wpc>>

UHooks ==
    /\ upc = "hooks"
    /\ hooks' = FALSE
    /\ upc' = "notes"
    /\ UNCHANGED <<key, graph, tomb, pending, notes, dirty, lock, runs, fails, wpc>>

UNotes ==
    /\ upc = "notes"
    /\ notes' = IF DeleteNotes THEN FALSE ELSE notes
    /\ upc' = IF DeleteGraph /\ key
              THEN (IF Fix THEN "check" ELSE "glock")
              ELSE "unset"
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, dirty, lock, runs, fails, wpc>>

(* Design D5: take the lock for the second check.                          *)
UGLock ==
    /\ upc = "glock"
    /\ lock = "free"
    /\ lock' = "u"
    /\ upc' = "check"
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, runs, fails, wpc>>

(* Design: check, then release, then remove_dir_all. Fix: check, then the  *)
(* rename under the held lock.                                             *)
UCheck ==
    /\ upc = "check"
    /\ IF graph = "ok"
       THEN /\ upc' = IF Fix THEN "rename" ELSE "rmdir"
            /\ lock' = IF Fix THEN lock ELSE "free"
       ELSE /\ upc' = "failed"
            /\ lock' = "free"
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, runs, fails, wpc>>

(* Fix step 2: one rename(2) in the parent directory, then the record.      *)
(* Late: only the record here; the rename is URename2 after the release.   *)
URename ==
    /\ upc = "rename"
    /\ IF Late
       THEN UNCHANGED <<graph, tomb>>
       ELSE /\ graph' = "gone"
            /\ tomb' = "full"
    /\ pending' = TRUE
    /\ upc' = "unset"
    /\ UNCHANGED <<hooks, key, notes, dirty, lock, runs, fails, wpc>>

(* Late: the rename after the release. It can fail (Windows: a worker      *)
(* holds the lock file open inside <graph>).                               *)
URename2 ==
    /\ upc = "rename2"
    /\ \/ /\ fails < MaxFails
          /\ fails' = fails + 1
          /\ upc' = "failed"
          /\ UNCHANGED <<graph, tomb>>
       \/ /\ graph' = "gone"
          /\ tomb' = "full"
          /\ upc' = "rmdir"
          /\ UNCHANGED fails
    /\ UNCHANGED <<hooks, key, pending, notes, dirty, lock, runs, wpc>>

(* remove_dir_all, first half. Design: on <graph>. Fix: on the tombstone.  *)
URmdir ==
    /\ upc = "rmdir"
    /\ IF Fix
       THEN /\ tomb' = IF tomb = "none" THEN "none" ELSE "partial"
            /\ UNCHANGED graph
       ELSE /\ graph' = "partial"
            /\ UNCHANGED tomb
    /\ upc' = "rmdir2"
    /\ UNCHANGED <<hooks, key, pending, notes, dirty, lock, runs, fails, wpc>>

(* remove_dir_all, second half: it fails on an injected error, or when a   *)
(* worker put a file back into the directory.                              *)
URmdir2 ==
    /\ upc = "rmdir2"
    /\ \/ /\ fails < MaxFails
          /\ fails' = fails + 1
          /\ upc' = "failed"
          /\ UNCHANGED <<graph, tomb>>
       \/ /\ ~Fix /\ dirty
          /\ upc' = "failed"
          /\ UNCHANGED <<graph, tomb, fails>>
       \/ /\ ~(~Fix /\ dirty)
          /\ IF Fix THEN /\ tomb' = "none" /\ UNCHANGED graph
                    ELSE /\ graph' = "gone" /\ UNCHANGED tomb
          /\ upc' = IF Fix THEN "unpend" ELSE "unset"
          /\ UNCHANGED fails
    /\ UNCHANGED <<hooks, key, pending, notes, dirty, lock, runs, wpc>>

UUnpend ==
    /\ upc = "unpend"
    /\ pending' = FALSE
    /\ upc' = "done"
    /\ UNCHANGED <<hooks, key, graph, tomb, notes, dirty, lock, runs, fails, wpc>>

UUnset ==
    /\ upc = "unset"
    /\ key' = FALSE
    /\ upc' = IF Fix THEN "release" ELSE "done"
    /\ UNCHANGED <<hooks, graph, tomb, pending, notes, dirty, lock, runs, fails, wpc>>

URelease ==
    /\ upc = "release"
    /\ lock' = IF lock = "u" THEN "free" ELSE lock
    /\ upc' = IF pending THEN (IF Late THEN "rename2" ELSE "rmdir") ELSE "done"
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, runs, fails, wpc>>

----------------------------------------------------------------------------
(* A hook worker. git starts it only while the hook line is there.         *)
WSpawn(w) ==
    /\ wpc[w] = "none"
    /\ hooks
    /\ wpc' = [wpc EXCEPT ![w] = "read"]
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, lock, upc, runs, fails>>

(* marker::open: no key or no marker is a silent no-op.                    *)
WRead(w) ==
    /\ wpc[w] = "read"
    /\ wpc' = [wpc EXCEPT ![w] = IF key /\ graph = "ok" THEN "wait" ELSE "done"]
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, dirty, lock, upc, runs, fails>>

(* GraphLock::acquire: open <graph>/giraph.lock with create(true), lock.   *)
(* A gone directory fails the open. A half-deleted one gets the file back. *)
WLock(w) ==
    /\ wpc[w] = "wait"
    /\ \/ /\ graph = "gone"
          /\ wpc' = [wpc EXCEPT ![w] = "done"]
          /\ UNCHANGED <<lock, dirty>>
       \/ /\ graph # "gone"
          /\ lock = "free"
          /\ lock' = w
          /\ dirty' = (dirty \/ graph = "partial")
          /\ wpc' = [wpc EXCEPT ![w] = "locked"]
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, notes, upc, runs, fails>>

(* sync::run under the lock: tags, HEAD, the note. Fix: it reads the key   *)
(* again first and does nothing when the key is gone.                      *)
WWrite(w) ==
    /\ wpc[w] = "locked"
    /\ LET go == IF Fix THEN key /\ graph = "ok" ELSE TRUE IN
       /\ notes' = (notes \/ (go /\ graph = "ok"))
       /\ dirty' = (dirty \/ (go /\ graph = "partial"))
    /\ lock' = "free"
    /\ wpc' = [wpc EXCEPT ![w] = "done"]
    /\ UNCHANGED <<hooks, key, graph, tomb, pending, upc, runs, fails>>

(* The end: the user runs no more, and no worker runs. A stutter step, so  *)
(* TLC reports a real deadlock (a stuck lock wait) and not this end.       *)
Terminated ==
    /\ upc \in {"done", "failed"}
    /\ runs = MaxRuns
    /\ \A w \in Workers : wpc[w] \in {"none", "done"}
    /\ UNCHANGED vars

Next ==
    \/ Terminated
    \/ Start \/ Plan \/ Stop \/ ULock \/ UHooks \/ UNotes \/ UGLock \/ UCheck
    \/ URename \/ URename2 \/ URmdir \/ URmdir2 \/ UUnpend \/ UUnset \/ URelease
    \/ \E w \in Workers : WSpawn(w) \/ WRead(w) \/ WLock(w) \/ WWrite(w)

Spec == Init /\ [][Next]_vars

----------------------------------------------------------------------------
WorkersIdle == \A w \in Workers : wpc[w] \in {"none", "done"}

(* S1: a run that reports success with --delete-notes leaves no note,      *)
(* also after the workers in flight end.                                   *)
NotesStayDeleted == (upc = "done" /\ DeleteNotes /\ WorkersIdle) => ~notes

(* S2: no write goes into a half-deleted graph directory.                  *)
NoWriteIntoDelete == ~dirty

(* S3: a run that reports success with --delete-graph leaves no graph      *)
(* directory and no tombstone.                                             *)
GraphGoneWhenDone == (upc = "done" /\ DeleteGraph) => (graph = "gone" /\ tomb = "none")

(* S4: recovery. When the user has used every run, no worker runs, and     *)
(* fewer runs failed than were started, the graph directory is gone.       *)
(* With MaxRuns = MaxFails + 1, one run is free of injected failures.      *)
Recovered ==
    (DeleteGraph /\ runs = MaxRuns /\ upc \in {"done", "failed"} /\ WorkersIdle /\ fails < runs)
        => (graph = "gone" /\ tomb = "none")

=============================================================================
