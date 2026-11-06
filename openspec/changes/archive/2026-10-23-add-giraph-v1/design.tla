---------------------------- MODULE design ----------------------------
(***************************************************************************)
(* giraph v1: hook / graph-repo / watcher / remote state machine.      *)
(*                                                                         *)
(* Abstraction (see design.md "Model-check findings"):                    *)
(*  - A source tree maps each file to a value or ABSENT. Index(t, e) is    *)
(*    the full graph that engine version e builds for tree t.              *)
(*  - Resolution reads are content dependent: "a" always probes "b", and   *)
(*    probes "c" only when t["b"] = 1. A partition holds the file value,   *)
(*    the set of <<path, value>> pairs that its resolver read (present or  *)
(*    ABSENT), and an engine-dependent part (the output for "a" changes    *)
(*    with the engine version). The recorded deps of a partition are its  *)
(*    read paths. Deps are stored per delta (inside the partition) and     *)
(*    Affected is computed from the deps of the FOLDED base graph (D7).    *)
(*  - A graph revision (gid) is a graph-repo commit object. It carries a   *)
(*    delta (a set of <<file, partition>> pairs that replace partitions)  *)
(*    and the engine fingerprint. gid = <<source sha, parent gid, engine>> *)
(*    models a content-addressed, machine-independent commit id (E2).      *)
(*  - tag[c] is refs/tags/src/<c> in the graph repo (truth, shared by all  *)
(*    graph worktrees). note[c] is refs/notes/codegraph on source commit c *)
(*    (mirror). The note body is <<source sha, graph rev>>.               *)
(*  - Worktrees W (E1): each source worktree w has its own HEAD, working   *)
(*    tree, graph worktree HEAD gHead[w], WORKING file working[w], and     *)
(*    watcher. Commits, tags, notes, and objects are shared.               *)
(*  - One hook runner drains a queue of <<worktree, commit>> events. It    *)
(*    holds the graph repo lock (one flock in the graph common dir) from   *)
(*    Begin to Finish. A crash drops the event and releases the lock.      *)
(*  - The watcher of w can be on or off. It computes WORKING outside the   *)
(*    lock, then validates and writes WORKING under the lock. Its per-     *)
(*    cycle Sync(HEAD) is the Recover action. Stopping it deletes WORKING. *)
(*  - Reset moves HEAD with no hook event (git reset --hard, update-ref).  *)
(*  - Upgrade replaces the giraph binary with a new engine version.     *)
(*  - Remote (E2): another machine indexes the shared source history with *)
(*    any engine version (RemoteIndex) and pushes its notes. `giraph     *)
(*    push` sends objects and tags create-only, then a notes ref that      *)
(*    holds only notes that mirror a remote tag (NotesFilter). `giraph   *)
(*    fetch` adopts a remote tag create-only (local wins) only if it       *)
(*    passes the acceptance rule and its fold equals the full index of its *)
(*    source tree with the local engine (VerifyFold), and writes the note  *)
(*    of each adopted tag. Remote notes (rnote) are merged `-s ours`, then *)
(*    each note is rewritten from its local tag or removed (verify pass).  *)
(*  - Revision 5 (Codex re-review): push has four phases (tag push, remote *)
(*    snapshot, notes build, notes push with a compare on the fetched      *)
(*    notes version), and fetch has three (check outside the lock, one     *)
(*    locked create-only adoption per step, notes merge and verify). The   *)
(*    lock is free between phases. RemoteTagEdit lets a foreign writer     *)
(*    move or delete a remote tag at any time (ghost rtouched).            *)
(*  - A graph object also carries `over`: NONE, or <<sha, delta>> when its *)
(*    deltas/ tree rewrites the entry of ancestor `sha` (Codex B5).        *)
(*    OwnDeltaRead: the fold reads each link's delta from its own commit   *)
(*    (the implementation proves the tip tree truthful link by link).      *)
(*    Without it, every override in the chain replaces that link's delta. *)
(*  - Hook deadline (D10): a git child of the hook can stall (HStall,      *)
(*    lock held). The supervisor kills the worker at the deadline          *)
(*    (HDeadline): a crash-like event that frees the lock.                 *)
(*  - Revision 6 (Codex B3): a stall inside a git write that takes a git   *)
(*    lock file (tag, note, graph HEAD) is killed only at the write        *)
(*    deadline and leaves the lock file (glock). While glock holds, every *)
(*    graph write fails. giraph never removes it (GitLockKept); only    *)
(*    the user does (UserUnlock), so liveness excludes it like a conflict. *)
(*    Mutant KeepGitLocks = FALSE is the old auto-removal at HBegin.      *)
(*  - Revision 6 (Codex M1): fetch adoption writes tags only; the notes   *)
(*    reconcile runs over the union of tags and notes (UnionReconcile).    *)
(*    Mutant UnionReconcile = FALSE reconciles over the notes only.        *)
(*  - Acceptance rule (D8, T1): tag src/<c> -> g is accepted only if the   *)
(*    source sha of g (g[1]) is c or an ancestor of c (any parent). Any    *)
(*    other tag is a conflict: the tag keeps its value, the run fails, no  *)
(*    repair. RemoteForge / LocalForge plant foreign tags (a forged ref on *)
(*    the graph remote; a local ref from a plain `git fetch --tags` or     *)
(*    `update-ref`) that point at a real object of a non-ancestor commit.  *)
(*    RemoteForgeFold plants a tag that passes the rule but whose object   *)
(*    has a wrong (empty) delta; RemoteForgeTree plants one whose own      *)
(*    delta is right but whose tree rewrites its parent's delta.           *)
(*  - sync::run order: lock, stale WORKING delete (F1), best-effort graph  *)
(*    worktree prune, targets, HEAD repair. The prune changes no modeled   *)
(*    state, so it is a no-op inside HBegin after StaleDrop. A crash in    *)
(*    the prune is HCrash. Mutant PruneBestEffort = FALSE puts a failing   *)
(*    prune (stray directory) before the delete and lets it abort the run. *)
(*  - Merge and rebase follow the first parent only (AC-7). Merge content  *)
(*    is abstracted as "take the tree of the other parent". parent2 keeps  *)
(*    the merged parent for the ancestor test of the acceptance rule.      *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Files,        \* source files: {"a", "b", "c"}
    Vals,         \* file contents, e.g. {0, 1}
    W,            \* source worktrees, e.g. {"w1"} or {"w1", "w2"}
    ABSENT,       \* model value: the path is not in the tree
    MaxOps,       \* bound on user git operations (commit, rewrite, merge, checkout, reset)
    MaxEdits,     \* bound on working-tree edits
    MaxCrashes,   \* bound on hook crashes
    MaxEng,       \* highest engine version (Upgrade goes 1 -> MaxEng)
    MaxToggles,   \* bound on watcher start/stop actions
    MaxRemote,    \* bound on remote actions (remote index, push, fetch)
    NONE, ROOT,   \* model values
    FFOLD, FTREE, \* model values: id markers of forged objects
    ReResolve,    \* design switch: re-resolve files whose deps changed (M1)
    Validate,     \* design switch: watcher re-checks HEAD before write (M2)
    NoteSelfCheck, \* design switch: a note names its source sha; readers check it (M3)
    SyncOnInvoke, \* design switch: every watcher cycle runs Sync(HEAD) (M5)
    RecordAbsent, \* design switch: the ModuleView records probes that found nothing (M6)
    EngineFingerprint, \* design switch: fingerprint mismatch => Affected = all files (M7)
    FinishRecheck, \* design switch: the last locked step deletes a stale WORKING again (F6)
    RawNotesFetch, \* unsupported user config: plain `git fetch` writes remote notes (M9)
    TagCheck,     \* design switch: acceptance rule for existing / fetched tags (T1, M11)
    BaseCheck,    \* design switch: the base walk skips tags that fail the rule (F7, M12)
    PruneBestEffort, \* design switch: F1 delete first, prune errors never abort (M10)
    VerifyFold,   \* design switch: fetch adopts a tag only if its fold = full index (M14)
    OwnDeltaRead, \* design switch: each link's delta comes from its own commit (M15)
    NotesFilter,  \* design switch: push sends only notes that mirror a remote tag (M17)
    Deadline,     \* design switch: the supervisor kills a stalled hook (M16)
    PushSnapshot, \* design switch: push builds notes from an ls-remote snapshot taken after the tag push (M18)
    NotesCAS,     \* design switch: the notes push is rejected when the remote notes moved since the fetch (M19)
    Revalidate,   \* design switch: each fetch batch re-reads local tags under the lock, create-only (M20)
    KeepGitLocks, \* design switch: giraph never removes a git lock file (B3, M22)
    UnionReconcile, \* design switch: the fetch notes reconcile covers tags without notes (M1, M23)
    ForgeKinds,   \* subset of {"rule", "local", "fold", "tree", "edit"}: enabled foreign writers
    MaxForge      \* bound on foreign tags (all forge kinds)

AllVals == Vals \cup {ABSENT}
EmptyG  == [f \in Files |-> NONE]

\* Paths that the resolver of f probes in tree t (content dependent).
Probes(t, f) ==
    IF f = "a" THEN {"b"} \cup (IF t["b"] = 1 THEN {"c"} ELSE {})
    ELSE {}

Reads(t, f) == {<<p, t[p]>> : p \in Probes(t, f)}

\* Partition of f: <<value, reads, engine part>>. NONE when f is absent.
Index(t, e) ==
    [f \in Files |-> IF t[f] = ABSENT THEN NONE
                     ELSE <<t[f], Reads(t, f), IF f = "a" THEN e ELSE 0>>]

\* Deps that the ModuleView records for one partition.
Recorded(part) ==
    IF part = NONE THEN {}
    ELSE {r[1] : r \in {x \in part[2] : RecordAbsent \/ x[2] # ABSENT}}

\* Dependency pairs <<file, path>> of a folded graph.
FDeps(G) == UNION {{<<f, p>> : p \in Recorded(G[f])} : f \in Files}

Apply(G, D) ==
    [f \in Files |-> IF \E p \in D : p[1] = f
                     THEN (CHOOSE p \in D : p[1] = f)[2]
                     ELSE G[f]]

Changed(t1, t2) == {f \in Files : t1[f] # t2[f]}

\* D7 Affected rule over the folded base graph G (engine eb) for t1 -> t2
\* built by engine e.
Affected(G, eb, t1, t2, e) ==
    IF EngineFingerprint /\ eb # e THEN Files
    ELSE LET ch == Changed(t1, t2) IN
         ch \cup (IF ReResolve THEN {f \in Files : \E p \in ch : <<f, p>> \in FDeps(G)}
                  ELSE {})

\* graph::diff: only partitions that differ from the fold enter the delta.
Delta(G, eb, t1, t2, e) ==
    LET new == Index(t2, e) IN
    {<<f, new[f]>> : f \in {g \in Affected(G, eb, t1, t2, e) : new[g] # G[g]}}

VARIABLES
    commits, parent, parent2, tree, head, wt, ops, edits, crashes, eng, \* source repo
    tag, note, gobj, gHead, working,                      \* graph repo
    rtag, robj, rops, rnote, forges, forged, stray,       \* remote graph repo, foreign writers
    rver, rtouched,                                       \* remote notes version, shas whose remote tag a foreign writer moved
    pphase, pbase, pver, psnap, pnotes,                   \* phased push
    fpc, fset, fnotes,                                    \* phased fetch
    queue, hpc, hw, hs, hbase, hdelta, hgid,              \* hook runner
    won, toggles, wpc, wbase, wsnap, weng,                \* watchers
    dirty,                                                \* HEAD event not yet repaired, per worktree
    glock                                                 \* a git lock file left by a write-deadline kill

src    == <<commits, parent, parent2, tree, head, wt, ops, edits, crashes, eng>>
graph  == <<tag, note, gobj, gHead, working>>
remote == <<rtag, robj, rops, rnote, forges, forged, stray, rver, rtouched,
            pphase, pbase, pver, psnap, pnotes, fpc, fset, fnotes>>
hook   == <<queue, hpc, hw, hs, hbase, hdelta, hgid>>
watch  == <<won, toggles, wpc, wbase, wsnap, weng>>
vars   == <<src, graph, remote, hook, watch, dirty, glock>>

Ids == 0..(1 + MaxOps)

ObjIn(objs, g) == CHOOSE o \in objs : o.id = g
\* Tree overrides <<sha, delta>> along the chain of g.
RECURSIVE Overs(_, _)
Overs(objs, g) == LET o == ObjIn(objs, g) IN
                  (IF o.over = NONE THEN {} ELSE {o.over})
                  \cup (IF o.parent = NONE THEN {} ELSE Overs(objs, o.parent))
\* Fold of g where the link of source sha x reads its delta from ov if ov
\* rewrites x (tip-tree reading), else from its own object.
RECURSIVE FoldWith(_, _, _)
FoldWith(objs, g, ov) ==
    LET o == ObjIn(objs, g)
        d == IF \E x \in ov : x[1] = o.id[1] THEN (CHOOSE x \in ov : x[1] = o.id[1])[2] ELSE o.delta
    IN IF o.parent = NONE THEN Apply(EmptyG, d) ELSE Apply(FoldWith(objs, o.parent, ov), d)
FoldIn(objs, g) == FoldWith(objs, g, IF OwnDeltaRead THEN {} ELSE Overs(objs, g))
\* Objects that a foreign writer made (RemoteForgeFold, RemoteForgeTree).
Forged(g) == g[2] \in {FFOLD, FTREE}
Obj(g)  == ObjIn(gobj, g)
Fold(g) == FoldIn(gobj, g)

\* Source commit c and all its ancestors (every parent).
RECURSIVE AncOrSelf(_)
AncOrSelf(c) == IF c = NONE THEN {} ELSE {c} \cup AncOrSelf(parent[c]) \cup AncOrSelf(parent2[c])

\* D8 acceptance rule: graph commit g may be the target of src/<c>.
OKFor(c, g) == g[1] \in AncOrSelf(c)
\* What the implementation accepts (TagCheck = FALSE: "accept any existing tag").
Accept(c, g) == ~TagCheck \/ OKFor(c, g)
\* A local tag that fails the rule.
Conflict(c) == tag[c] # NONE /\ ~OKFor(c, tag[c])
Blocked(c)  == tag[c] # NONE /\ ~Accept(c, tag[c])

\* Tags that the base walk may use (F7: skip a tag that fails the rule).
BaseTags(tg) == [c \in Ids |-> IF tg[c] # NONE /\ (BaseCheck => Accept(c, tg[c]))
                               THEN tg[c] ELSE NONE]

\* Nearest tagged commit on the first-parent chain of c, for tag map tg.
RECURSIVE NTA(_, _)
NTA(tg, c) == IF c = NONE THEN NONE
              ELSE IF tg[c] # NONE THEN c ELSE NTA(tg, parent[c])

\* What one sync run decides for source commit s with engine e, over the
\* tag map tg and object set objs. Returns [gid, parent, delta, new].
\* new = FALSE means reuse an existing rev.
PlanIn(tg, objs, s, e) ==
    IF tg[s] # NONE THEN [gid |-> tg[s], parent |-> NONE, delta |-> {}, new |-> FALSE]
    ELSE LET b == NTA(BaseTags(tg), parent[s]) IN
         IF b = NONE
         THEN [gid |-> <<s, ROOT, e>>, parent |-> NONE,
               delta |-> {<<f, Index(tree[s], e)[f]>> : f \in Files}, new |-> TRUE]
         ELSE LET eb == ObjIn(objs, tg[b]).eng
                  d  == Delta(FoldIn(objs, tg[b]), eb, tree[b], tree[s], e) IN
              \* Empty delta: alias to the parent revision (AC-11), unless the
              \* engine changed. Then a header-only delta records the new
              \* fingerprint, so the next commit does not re-extract all files.
              IF d = {} /\ eb = e
              THEN [gid |-> tg[b], parent |-> NONE, delta |-> {}, new |-> FALSE]
              ELSE [gid |-> <<s, tg[b], e>>, parent |-> tg[b], delta |-> d, new |-> TRUE]

Plan(s, e) == PlanIn(tag, gobj, s, e)
NewObj(p, e) == [id |-> p.gid, parent |-> p.parent, eng |-> e, delta |-> p.delta, over |-> NONE]

WorkingCurrent(w) ==
    \/ working[w] = NONE /\ wt[w] = tree[head[w]]
    \/ working[w] # NONE /\ working[w].base = head[w] /\ working[w].snap = wt[w]

StaleDrop(w) ==
    [working EXCEPT ![w] = IF working[w] # NONE /\ working[w].base # head[w]
                           THEN NONE ELSE working[w]]

NewId == CHOOSE i \in Ids : i \notin commits

T0 == [f \in Files |-> IF f = "c" THEN ABSENT ELSE 0]
T1 == [f \in Files |-> IF f = "c" THEN ABSENT ELSE IF f = "b" THEN 1 ELSE 0]
RootId == <<1, ROOT, 1>>

---------------------------------------------------------------------------
Init ==
    /\ commits = {0, 1}
    /\ parent  = [i \in Ids |-> IF i = 1 THEN 0 ELSE NONE]
    /\ parent2 = [i \in Ids |-> NONE]
    \* In tree 1, "a" probes "c" (because b = 1) and "c" is ABSENT.
    /\ tree    = [i \in Ids |-> IF i = 1 THEN T1 ELSE T0]
    /\ head = [w \in W |-> 1] /\ wt = [w \in W |-> T1]
    /\ ops = 0 /\ edits = 0 /\ crashes = 0 /\ eng = 1
    \* giraph init: one root delta at HEAD (AC-12). Commit 0 stays untagged.
    /\ gobj  = {[id |-> RootId, parent |-> NONE, eng |-> 1,
                 delta |-> {<<f, Index(T1, 1)[f]>> : f \in Files}, over |-> NONE]}
    /\ tag   = [i \in Ids |-> IF i = 1 THEN RootId ELSE NONE]
    /\ note  = [i \in Ids |-> IF i = 1 THEN <<1, RootId>> ELSE NONE]
    /\ gHead = [w \in W |-> RootId]
    /\ working = [w \in W |-> NONE]
    /\ rtag = [i \in Ids |-> NONE] /\ robj = {} /\ rops = 0 /\ rnote = [i \in Ids |-> NONE]
    /\ forges = 0 /\ forged = {} /\ stray = FALSE
    /\ rver = 0 /\ rtouched = {}
    /\ pphase = "idle" /\ pbase = [i \in Ids |-> NONE] /\ pver = 0
    /\ psnap = [i \in Ids |-> NONE] /\ pnotes = [i \in Ids |-> NONE]
    /\ fpc = "idle" /\ fset = {} /\ fnotes = [i \in Ids |-> NONE]
    /\ queue = <<>> /\ hpc = "idle" /\ hw = NONE /\ hs = NONE /\ hbase = NONE
    /\ hdelta = {} /\ hgid = NONE
    /\ won = [w \in W |-> TRUE] /\ toggles = 0
    /\ wpc = [w \in W |-> "idle"] /\ wbase = [w \in W |-> NONE]
    /\ wsnap = [w \in W |-> NONE] /\ weng = [w \in W |-> NONE]
    /\ dirty = [w \in W |-> FALSE]
    /\ glock = FALSE

---------------------------------------------------------------------------
(* User / git actions. The git operation itself never waits on giraph. *)

UserPre == ops < MaxOps /\ Len(queue) < 3

\* git commit in worktree w (also covers --allow-empty, AC-11).
Commit(w) ==
    /\ UserPre /\ commits # Ids
    /\ LET c == NewId IN
       /\ commits' = commits \cup {c}
       /\ parent' = [parent EXCEPT ![c] = head[w]]
       /\ tree' = [tree EXCEPT ![c] = wt[w]]
       /\ head' = [head EXCEPT ![w] = c]
       /\ queue' = Append(queue, <<w, c>>)        \* post-commit
    /\ ops' = ops + 1
    /\ UNCHANGED <<parent2, wt, edits, crashes, eng, graph, remote,
                   hpc, hw, hs, hbase, hdelta, hgid, watch, dirty>>

\* git commit --amend or a one-commit rebase onto `onto`.
\* copy = TRUE models user config notes.rewriteRef covering refs/notes/codegraph:
\* git copies the OLD note to the NEW commit before post-rewrite runs.
Rewrite(w, onto, copy) ==
    /\ UserPre /\ commits # Ids /\ head[w] # 0
    /\ LET c == NewId IN
       /\ commits' = commits \cup {c}
       /\ parent' = [parent EXCEPT ![c] = onto]
       /\ tree' = [tree EXCEPT ![c] = wt[w]]
       /\ head' = [head EXCEPT ![w] = c]
       /\ note' = IF copy THEN [note EXCEPT ![c] = note[head[w]]] ELSE note
       /\ queue' = queue \o <<<<w, c>>, <<w, c>>>>  \* post-commit, then post-rewrite
    /\ ops' = ops + 1
    /\ UNCHANGED <<parent2, wt, edits, crashes, eng, tag, gobj, gHead, working, remote,
                   hpc, hw, hs, hbase, hdelta, hgid, watch, dirty>>

\* git merge other (non fast-forward, clean tree). First parent = head.
Merge(w, other) ==
    /\ UserPre /\ commits # Ids /\ other # head[w] /\ wt[w] = tree[head[w]]
    /\ LET c == NewId IN
       /\ commits' = commits \cup {c}
       /\ parent' = [parent EXCEPT ![c] = head[w]]
       /\ parent2' = [parent2 EXCEPT ![c] = other]
       /\ tree' = [tree EXCEPT ![c] = tree[other]]
       /\ head' = [head EXCEPT ![w] = c]
       /\ wt' = [wt EXCEPT ![w] = tree[other]]
       /\ queue' = Append(queue, <<w, c>>)        \* post-merge
    /\ ops' = ops + 1
    /\ UNCHANGED <<edits, crashes, eng, graph, remote,
                   hpc, hw, hs, hbase, hdelta, hgid, watch, dirty>>

\* git checkout c in worktree w (clean tree only).
Checkout(w, c) ==
    /\ UserPre /\ c # head[w] /\ wt[w] = tree[head[w]]
    /\ head' = [head EXCEPT ![w] = c] /\ wt' = [wt EXCEPT ![w] = tree[c]]
    /\ queue' = Append(queue, <<w, c>>)           \* post-checkout
    /\ ops' = ops + 1
    /\ UNCHANGED <<commits, parent, parent2, tree, edits, crashes, eng, graph, remote,
                   hpc, hw, hs, hbase, hdelta, hgid, watch, dirty>>

\* git reset --hard c (or update-ref): HEAD of w moves and NO hook runs.
\* F5: this is an unrepaired HEAD event, the same as a crashed hook.
Reset(w, c) ==
    /\ UserPre /\ c # head[w]
    /\ head' = [head EXCEPT ![w] = c] /\ wt' = [wt EXCEPT ![w] = tree[c]]
    /\ dirty' = [dirty EXCEPT ![w] = TRUE]
    /\ ops' = ops + 1
    /\ UNCHANGED <<commits, parent, parent2, tree, edits, crashes, eng, graph, remote, hook, watch>>

\* Edit one working-tree file: change, add (from ABSENT), or delete (to ABSENT).
Edit(w, f, v) ==
    /\ edits < MaxEdits /\ wt[w][f] # v
    /\ wt' = [wt EXCEPT ![w][f] = v] /\ edits' = edits + 1
    /\ UNCHANGED <<commits, parent, parent2, tree, head, ops, crashes, eng,
                   graph, remote, hook, watch, dirty>>

\* The user installs a new giraph binary (new engine fingerprint).
Upgrade ==
    /\ eng < MaxEng
    /\ eng' = eng + 1
    /\ UNCHANGED <<commits, parent, parent2, tree, head, wt, ops, edits, crashes,
                   graph, remote, hook, watch, dirty>>

---------------------------------------------------------------------------
(* Remote (E2). Another machine shares the source history. *)

\* Remote variables that only the phased push and fetch change.
pvars == <<pphase, pbase, pver, psnap, pnotes>>
fvars == <<fpc, fset, fnotes>>

\* Tags of the other machine: it runs the same design, so it never adopted
\* a remote tag that fails the rule. Honest remote indexing uses only these.
RT == [c \in Ids |-> IF rtag[c] # NONE /\ OKFor(c, rtag[c]) /\ ~Forged(rtag[c])
                     THEN rtag[c] ELSE NONE]

\* The other machine runs its hooks (atomic here) with any engine version,
\* and pushes the note of its tag (push sends notes).
RemoteIndex(c, e) ==
    /\ rops < MaxRemote /\ rtag[c] = NONE
    /\ LET p == PlanIn(RT, robj, c, e) IN
       /\ robj' = IF p.new THEN robj \cup {NewObj(p, e)} ELSE robj
       /\ rtag' = [rtag EXCEPT ![c] = p.gid]
       /\ rnote' = [rnote EXCEPT ![c] = <<c, p.gid>>]
    /\ rops' = rops + 1 /\ rver' = rver + 1
    /\ UNCHANGED <<src, graph, forges, forged, stray, rtouched, pvars, fvars, hook, watch, dirty>>

\* giraph push, in four phases (Codex re-review). Another machine and a
\* foreign writer can act between any two phases.
\* (1) PushTags: push runs fetch first, which reads the remote notes ref
\* (pbase, version pver); then objects and tags travel create-only (git
\* refuses to update an existing tag without --force).
PushTags ==
    /\ rops < MaxRemote /\ pphase = "idle"
    /\ robj' = robj \cup gobj
    /\ rtag' = [c \in Ids |-> IF rtag[c] = NONE THEN tag[c] ELSE rtag[c]]
    /\ pbase' = rnote /\ pver' = rver /\ pphase' = "snap"
    /\ rops' = rops + 1
    /\ UNCHANGED <<src, graph, rnote, forges, forged, stray, rver, rtouched, psnap, pnotes,
                   fvars, hook, watch, dirty>>

\* (2) PushSnap: `ls-remote` of the remote tags after the tag push.
PushSnap ==
    /\ pphase = "snap"
    /\ psnap' = rtag /\ pphase' = "build"
    /\ UNCHANGED <<src, graph, rtag, robj, rops, rnote, forges, forged, stray, rver, rtouched,
                   pbase, pver, pnotes, fvars, hook, watch, dirty>>

\* (3) PushBuild: with NotesFilter, a note per snapshot tag with that tag's
\* body, from a local note or a fetched remote note with that body. Mutant
\* M18 (PushSnapshot = FALSE) takes the local tags as the remote state.
\* Mutant M17 (NotesFilter = FALSE) takes all local notes.
PushBuild ==
    /\ pphase = "build"
    /\ pnotes' = [c \in Ids |->
         LET t == IF PushSnapshot THEN psnap[c] ELSE tag[c] IN
         IF NotesFilter
         THEN IF t # NONE /\ (note[c] = <<c, t>> \/ pbase[c] = <<c, t>>) THEN <<c, t>> ELSE NONE
         ELSE IF note[c] # NONE THEN note[c] ELSE pbase[c]]
    /\ pphase' = "send"
    /\ UNCHANGED <<src, graph, rtag, robj, rops, rnote, forges, forged, stray, rver, rtouched,
                   pbase, pver, psnap, fvars, hook, watch, dirty>>

\* (4) PushNotes: the notes commit has the fetched remote notes commit as
\* its parent and goes without --force, so the remote rejects it when its
\* notes ref moved since the fetch (NotesCAS). Mutant M19 overwrites.
PushNotes ==
    /\ pphase = "send"
    /\ IF ~NotesCAS \/ rver = pver
       THEN rnote' = pnotes /\ rver' = rver + 1
       ELSE UNCHANGED <<rnote, rver>>
    /\ pphase' = "idle"
    /\ UNCHANGED <<src, graph, rtag, robj, rops, forges, forged, stray, rtouched,
                   pbase, pver, psnap, pnotes, fvars, hook, watch, dirty>>

PushNext == PushTags \/ PushSnap \/ PushBuild \/ PushNotes

\* A foreign writer (an admin with --force, or another tool) moves or
\* deletes a remote tag at any time. Ghost rtouched records the sha.
RemoteTagEdit(c, g) ==
    /\ "edit" \in ForgeKinds /\ forges < MaxForge
    /\ rtag[c] # NONE /\ g # rtag[c]
    /\ rtag' = [rtag EXCEPT ![c] = g] /\ rtouched' = rtouched \cup {c}
    /\ forges' = forges + 1
    /\ UNCHANGED <<src, graph, robj, rops, rnote, forged, stray, rver, pvars, fvars, hook, watch, dirty>>

\* A user pushes a source notes ref to the remote by hand. The notes are
\* foreign: they mirror the remote tags, forged ones included.
HandPushNotes ==
    /\ rops < MaxRemote
    /\ rnote' = [c \in Ids |-> IF rtag[c] # NONE THEN <<c, rtag[c]>> ELSE rnote[c]]
    /\ rnote' # rnote /\ rops' = rops + 1 /\ rver' = rver + 1
    /\ UNCHANGED <<src, graph, rtag, robj, forges, forged, stray, rtouched, pvars, fvars, hook, watch, dirty>>

\* A foreign writer plants src/<c> on the graph remote. It points at a real
\* object whose source sha is not c and not an ancestor of c.
RemoteForge(c, g) ==
    /\ "rule" \in ForgeKinds
    /\ forges < MaxForge /\ rtag[c] = NONE /\ ~OKFor(c, g)
    /\ rtag' = [rtag EXCEPT ![c] = g] /\ forges' = forges + 1
    /\ UNCHANGED <<src, graph, robj, rops, rnote, forged, stray, rver, rtouched, pvars, fvars, hook, watch, dirty>>

\* A foreign writer plants src/<c> -> a new object for c on top of the
\* remote object g of a strict ancestor. It passes the acceptance rule.
\* "fold": the object's own delta is empty (a structurally valid lie).
\* "tree": its own delta is right, but its deltas/ tree rewrites the entry
\* of g's source sha to the empty delta (Codex B5).
RemoteForgeObj(c, g, kind) ==
    /\ kind \in ForgeKinds /\ forges < MaxForge /\ rtag[c] = NONE
    /\ g[1] \in AncOrSelf(parent[c])
    /\ LET og == ObjIn(robj, g)
           e  == og.eng
           o  == [id |-> <<c, IF kind = "fold" THEN FFOLD ELSE FTREE, e>>, parent |-> g, eng |-> e,
                  delta |-> IF kind = "fold" THEN {}
                            ELSE Delta(FoldIn(robj, g), e, tree[g[1]], tree[c], e),
                  over |-> IF kind = "fold" THEN NONE ELSE <<g[1], {}>>]
       IN /\ robj' = robj \cup {o}
          /\ rtag' = [rtag EXCEPT ![c] = o.id]
    /\ forges' = forges + 1
    /\ UNCHANGED <<src, graph, rops, rnote, forged, stray, rver, rtouched, pvars, fvars, hook, watch, dirty>>

\* A local src/<c> that giraph did not write (plain `git fetch --tags` in
\* the graph repo, or `update-ref`). No lock. Ghost `forged` records it.
LocalForge(c, g) ==
    /\ "local" \in ForgeKinds
    /\ forges < MaxForge /\ tag[c] = NONE /\ ~OKFor(c, g)
    /\ tag' = [tag EXCEPT ![c] = g] /\ forges' = forges + 1
    /\ forged' = forged \cup {c}
    /\ UNCHANGED <<src, note, gobj, gHead, working, rtag, robj, rops, rnote, stray,
                   rver, rtouched, pvars, fvars, hook, watch, dirty>>

\* Fetch check for remote tag src/<c> -> g over objects objs: the D8 rule,
\* then (VerifyFold) the local engine and FoldEqualsIndex against a full
\* index of tree[c].
Adoptable(objs, c, g) ==
    /\ Accept(c, g)
    /\ VerifyFold => /\ ObjIn(objs, g).eng = eng
                     /\ FoldIn(objs, g) = Index(tree[c], eng)

\* giraph fetch, in phases (Codex M3). The lock is released between
\* phases and between adoption batches, so hooks and the watcher run in
\* between. (1) FetchCheck, outside the lock: fetch objects, the tracking
\* refs (pruned, so they equal rtag now) and the remote notes; check each
\* remote tag with no local tag (Adoptable). fset holds the checked pairs.
FetchCheck ==
    /\ rops < MaxRemote /\ fpc = "idle"
    /\ gobj' = gobj \cup robj
    /\ fset' = {<<c, rtag[c]>> : c \in {d \in Ids : tag[d] = NONE /\ rtag[d] # NONE
                                            /\ Adoptable(gobj \cup robj, d, rtag[d])}}
    /\ fnotes' = rnote /\ fpc' = "adopt"
    /\ rops' = rops + 1
    /\ UNCHANGED <<src, tag, note, gHead, working, rtag, robj, rnote, forges, forged, stray,
                   rver, rtouched, pvars, hook, watch, dirty>>

\* (2) FetchAdopt: one locked batch (one pair here; a batch of many is a
\* run of these steps with no other step between). It writes the tag only;
\* the note comes from the reconcile of FetchNotes. With Revalidate the
\* batch re-reads the local tag under the lock and creates only an absent
\* tag (update-ref create); a tag that a hook wrote since the check wins
\* and is a conflict. Mutant M20 writes the checked tag regardless.
FetchAdopt ==
    /\ fpc = "adopt" /\ hpc = "idle" /\ ~glock
    /\ \E pr \in fset :
         /\ fset' = fset \ {pr}
         /\ IF ~Revalidate \/ tag[pr[1]] = NONE
            THEN tag' = [tag EXCEPT ![pr[1]] = pr[2]]
            ELSE UNCHANGED tag
    /\ UNCHANGED <<src, note, gobj, gHead, working, rtag, robj, rops, rnote, forges, forged, stray,
                   rver, rtouched, pvars, fpc, fnotes, hook, watch, dirty>>

\* (3) FetchNotes, under the lock: merge the fetched remote notes `-s ours`,
\* then reconcile over the union of tags and notes (UnionReconcile): a tag
\* gets its note, a note without a tag is removed. The code verifies in batches too; each note is
\* decided from the current tag under the lock, so one step models it.
\* (4) The HEAD repair of sync::run is left to Recover (the same step).
FetchNotes ==
    /\ fpc = "adopt" /\ fset = {} /\ hpc = "idle" /\ ~glock
    /\ LET nm == [c \in Ids |-> IF note[c] = NONE THEN fnotes[c] ELSE note[c]] IN
       note' = [c \in Ids |-> IF tag[c] # NONE /\ (UnionReconcile \/ nm[c] # NONE)
                              THEN <<c, tag[c]>> ELSE NONE]
    /\ fpc' = "idle" /\ fnotes' = [i \in Ids |-> NONE]
    /\ UNCHANGED <<src, tag, gobj, gHead, working, rtag, robj, rops, rnote, forges, forged, stray,
                   rver, rtouched, pvars, fset, hook, watch, dirty>>

FetchNext == FetchCheck \/ FetchAdopt \/ FetchNotes

\* Unsupported: a user refspec fetches remote notes straight into
\* refs/notes/codegraph.
RawNoteFetch ==
    /\ RawNotesFetch /\ rops < MaxRemote
    /\ note' = [c \in Ids |-> IF rnote[c] # NONE THEN rnote[c] ELSE note[c]]
    /\ rops' = rops + 1
    /\ UNCHANGED <<src, tag, gobj, gHead, working, rtag, robj, rnote, forges, forged, stray,
                   rver, rtouched, pvars, fvars, hook, watch, dirty>>

\* Mutant M10 only: a stray directory in <graph>.worktrees/ makes every
\* prune fail. With PruneBestEffort the prune logs and skips it, and no
\* modeled variable depends on it, so the action is left out.
StrayDir ==
    /\ ~PruneBestEffort /\ ~stray
    /\ stray' = TRUE
    /\ UNCHANGED <<src, graph, rtag, robj, rops, rnote, forges, forged, rver, rtouched, pvars, fvars,
                   hook, watch, dirty>>

PruneFails == ~PruneBestEffort /\ stray

---------------------------------------------------------------------------
(* Hook runner: Begin -> (Write) -> Tag -> Note -> Finish. Holds the lock. *)

\* A failed run: logged, lock released, the HEAD event stays unrepaired.
HFail ==
    /\ hpc' = "idle" /\ hw' = NONE /\ hs' = NONE /\ hbase' = NONE /\ hdelta' = {} /\ hgid' = NONE

HBegin ==
    /\ hpc = "idle" /\ queue # <<>>
    /\ queue' = Tail(queue)
    /\ LET ev == Head(queue) IN LET w == ev[1] IN LET s == ev[2] IN
       LET p == Plan(s, eng) IN
       IF PruneFails
       THEN \* M10: prune runs first and aborts the run; no F1 delete.
            /\ HFail /\ dirty' = [dirty EXCEPT ![w] = TRUE]
            /\ UNCHANGED <<src, graph, remote, watch>>
       ELSE \* Step 2 (F1): drop a stale WORKING of THIS worktree first.
            \* Step 3: best-effort prune (no modeled effect).
            /\ working' = StaleDrop(w)
            /\ IF Blocked(s)
               THEN \* T1 conflict: the tag keeps its value, the run fails.
                    /\ HFail /\ dirty' = [dirty EXCEPT ![w] = TRUE]
               ELSE /\ hw' = w /\ hs' = s /\ hgid' = p.gid /\ hbase' = p.parent
                    /\ hdelta' = p.delta
                    /\ hpc' = IF p.new THEN "write" ELSE "tag"
                    /\ UNCHANGED dirty
            /\ UNCHANGED <<src, tag, note, gobj, gHead, remote, watch>>

\* Write the graph commit object (deterministic id), no ref yet.
\* hgid[3] is the engine version that planned the delta.
HWrite ==
    /\ hpc = "write"
    /\ gobj' = gobj \cup {[id |-> hgid, parent |-> hbase, eng |-> hgid[3], delta |-> hdelta, over |-> NONE]}
    /\ hpc' = "tag"
    /\ UNCHANGED <<src, tag, note, gHead, working, remote,
                   queue, hw, hs, hbase, hdelta, hgid, watch, dirty>>

\* Create-only ref update: refs/tags/src/<hs>. Never moves an existing tag.
\* TagExists with another target goes through the acceptance rule.
HTag ==
    /\ hpc = "tag"
    /\ IF glock \/ (tag[hs] # NONE /\ ~Accept(hs, tag[hs]))
       THEN /\ HFail /\ dirty' = [dirty EXCEPT ![hw] = TRUE]
            /\ UNCHANGED <<src, graph, remote, queue, watch>>
       ELSE /\ tag' = IF tag[hs] = NONE THEN [tag EXCEPT ![hs] = hgid] ELSE tag
            /\ hpc' = "note"
            /\ UNCHANGED <<src, note, gobj, gHead, working, remote,
                           queue, hw, hs, hbase, hdelta, hgid, watch, dirty>>

HNote ==
    /\ hpc = "note"
    /\ note' = [note EXCEPT ![hs] = <<hs, tag[hs]>>]   \* always overwrite
    /\ hpc' = "finish"
    /\ UNCHANGED <<src, tag, gobj, gHead, working, remote,
                   queue, hw, hs, hbase, hdelta, hgid, watch, dirty>>

\* Read HEAD of hw again. Move graph HEAD of hw to tag[HEAD]. F6: drop a
\* WORKING of hw that became stale while the run held the lock. A HEAD
\* whose tag is a conflict fails the HEAD repair before both.
HFinish ==
    /\ hpc = "finish"
    /\ IF Blocked(head[hw])
       THEN /\ dirty' = [dirty EXCEPT ![hw] = TRUE]
            /\ UNCHANGED <<gHead, working>>
       ELSE /\ gHead' = IF tag[head[hw]] # NONE THEN [gHead EXCEPT ![hw] = tag[head[hw]]] ELSE gHead
            /\ working' = IF FinishRecheck THEN StaleDrop(hw) ELSE working
            /\ dirty' = IF tag[head[hw]] # NONE THEN [dirty EXCEPT ![hw] = FALSE] ELSE dirty
    /\ HFail
    /\ UNCHANGED <<src, tag, note, gobj, remote, queue, watch>>

\* A git child of the hook stalls: the run holds the lock and makes no
\* progress. Shares the crash budget. The object write takes no git lock
\* file ("stalled"); the tag, note, and graph HEAD writes do ("stalledw").
HStall ==
    /\ hpc \in {"write", "tag", "note", "finish"} /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1 /\ hpc' = IF hpc = "write" THEN "stalled" ELSE "stalledw"
    /\ UNCHANGED <<commits, parent, parent2, tree, head, wt, ops, edits, eng, graph, remote,
                   queue, hw, hs, hbase, hdelta, hgid, watch, dirty>>

\* The supervisor (D10) kills the stalled worker and its git children at
\* the deadline: a crash-like event. The kernel frees the lock. A stall in
\* a write section is killed at the write deadline and leaves its git lock
\* file (Codex B3).
HDeadline ==
    /\ Deadline /\ hpc \in {"stalled", "stalledw"}
    /\ dirty' = [dirty EXCEPT ![hw] = TRUE]
    /\ glock' = (glock \/ hpc = "stalledw")
    /\ HFail
    /\ UNCHANGED <<src, graph, remote, queue, watch>>

\* Crash at any point of a run: event lost, lock released, objects stay.
HCrash ==
    /\ hpc # "idle" /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1 /\ dirty' = [dirty EXCEPT ![hw] = TRUE]
    /\ HFail
    /\ UNCHANGED <<commits, parent, parent2, tree, head, wt, ops, edits, eng, graph, remote, queue, watch>>

---------------------------------------------------------------------------
(* Watcher of worktree w. Compute outside the lock; validate + write under it. *)

WatchStart(w) ==
    /\ ~won[w] /\ toggles < MaxToggles
    /\ won' = [won EXCEPT ![w] = TRUE] /\ toggles' = toggles + 1
    /\ UNCHANGED <<src, graph, remote, hook, wpc, wbase, wsnap, weng, dirty>>

\* watch --stop: the watcher deletes its WORKING when it stops (finding 17).
WatchStop(w) ==
    /\ won[w] /\ toggles < MaxToggles
    /\ won' = [won EXCEPT ![w] = FALSE] /\ toggles' = toggles + 1
    /\ working' = [working EXCEPT ![w] = NONE]
    /\ wpc' = [wpc EXCEPT ![w] = "idle"] /\ wbase' = [wbase EXCEPT ![w] = NONE]
    /\ wsnap' = [wsnap EXCEPT ![w] = NONE] /\ weng' = [weng EXCEPT ![w] = NONE]
    /\ UNCHANGED <<src, tag, note, gobj, gHead, remote, hook, dirty>>

\* The cycle computes only after its sync::run succeeded (no conflict at
\* HEAD, no aborting prune).
WCompute(w) ==
    /\ won[w] /\ wpc[w] = "idle" /\ ~WorkingCurrent(w) /\ tag[head[w]] # NONE
    /\ ~Blocked(head[w]) /\ ~PruneFails
    /\ wpc' = [wpc EXCEPT ![w] = "computed"] /\ wbase' = [wbase EXCEPT ![w] = head[w]]
    /\ wsnap' = [wsnap EXCEPT ![w] = wt[w]] /\ weng' = [weng EXCEPT ![w] = eng]
    /\ UNCHANGED <<src, graph, remote, hook, won, toggles, dirty>>

WWrite(w) ==
    /\ won[w] /\ wpc[w] = "computed" /\ hpc = "idle"     \* lock is free
    /\ LET b == wbase[w] IN
       working' = [working EXCEPT ![w] =
                     IF Validate /\ head[w] # b THEN working[w]   \* discard stale
                     ELSE IF wsnap[w] = tree[b] THEN NONE
                     ELSE [base |-> b, snap |-> wsnap[w], eng |-> weng[w],
                           delta |-> Delta(Fold(tag[b]), Obj(tag[b]).eng,
                                           tree[b], wsnap[w], weng[w])]]
    /\ wpc' = [wpc EXCEPT ![w] = "idle"] /\ wbase' = [wbase EXCEPT ![w] = NONE]
    /\ wsnap' = [wsnap EXCEPT ![w] = NONE] /\ weng' = [weng EXCEPT ![w] = NONE]
    /\ UNCHANGED <<src, tag, note, gobj, gHead, remote, hook, won, toggles, dirty>>

\* Watcher-side sync::run for HEAD of w: F1 delete, then tag, note, graph
\* HEAD. A conflict at HEAD fails after the delete; an aborting prune
\* (M10) fails before it.
Recover(w) ==
    /\ won[w] /\ SyncOnInvoke /\ hpc = "idle" /\ queue = <<>> /\ ~PruneFails
    /\ \/ tag[head[w]] = NONE \/ gHead[w] # tag[head[w]]
       \/ note[head[w]] # <<head[w], tag[head[w]]>>
       \/ (working[w] # NONE /\ working[w].base # head[w]) \/ dirty[w]
    /\ working' = StaleDrop(w)
    /\ IF Blocked(head[w]) \/ glock
       THEN UNCHANGED <<tag, note, gobj, gHead, dirty>>
       ELSE LET h == head[w] IN LET p == Plan(h, eng) IN
            /\ gobj' = IF p.new THEN gobj \cup {NewObj(p, eng)} ELSE gobj
            /\ tag' = [tag EXCEPT ![h] = p.gid]
            /\ note' = [note EXCEPT ![h] = <<h, p.gid>>]
            /\ gHead' = [gHead EXCEPT ![w] = p.gid]
            /\ dirty' = [dirty EXCEPT ![w] = FALSE]
    /\ UNCHANGED <<src, remote, hook, watch>>

---------------------------------------------------------------------------
UserNext ==
    \E w \in W :
       \/ Commit(w)
       \/ \E o \in commits, cp \in BOOLEAN : Rewrite(w, o, cp)
       \/ \E o \in commits : Merge(w, o)
       \/ \E c \in commits : Checkout(w, c)
       \/ \E c \in commits : Reset(w, c)
       \/ \E f \in Files, v \in AllVals : Edit(w, f, v)
       \/ WatchStart(w) \/ WatchStop(w)

ObjIds(objs) == {o.id : o \in objs}

RemoteNext ==
    \/ \E c \in commits, e \in 1..MaxEng : RemoteIndex(c, e)
    \/ PushNext \/ FetchNext \/ RawNoteFetch \/ HandPushNotes
    \/ \E c \in commits, g \in ObjIds(robj) \cup {NONE} : RemoteTagEdit(c, g)
    \/ \E c \in commits, g \in ObjIds(robj) : RemoteForge(c, g)
    \/ \E c \in commits, g \in ObjIds(robj), k \in {"fold", "tree"} : RemoteForgeObj(c, g, k)
    \/ \E c \in commits, g \in ObjIds(gobj) : LocalForge(c, g)
    \/ StrayDir

\* The user removes a git lock file that a kill left (Codex B3). No
\* fairness: a user may never do it.
UserUnlock ==
    /\ glock /\ glock' = FALSE
    /\ UNCHANGED <<src, graph, remote, hook, watch, dirty>>

\* Only HBegin (mutant M22), HDeadline, and UserUnlock change glock. Mutant
\* M22 (KeepGitLocks = FALSE) is the old age-based removal of a git lock
\* file right after the graph lock is taken (revision 5).
HookNext == (HBegin /\ glock' = (glock /\ KeepGitLocks))
            \/ ((HWrite \/ HTag \/ HNote \/ HFinish) /\ UNCHANGED glock) \/ HDeadline
WatchNext(w) == (WCompute(w) \/ WWrite(w)) /\ UNCHANGED glock
RecoverStep(w) == Recover(w) /\ UNCHANGED glock

Next == ((UserNext \/ Upgrade \/ RemoteNext \/ HCrash \/ HStall) /\ UNCHANGED glock)
        \/ HookNext \/ UserUnlock
        \/ \E w \in W : WatchNext(w) \/ RecoverStep(w)

Spec == Init /\ [][Next]_vars
FairSpec == Spec /\ WF_vars(HookNext)
            /\ \A w \in W : WF_vars(WatchNext(w)) /\ WF_vars(RecoverStep(w))

---------------------------------------------------------------------------
(* Properties *)

Quiescent == hpc = "idle" /\ queue = <<>>

\* A tag that passes the acceptance rule.
TagOK(c) == tag[c] # NONE /\ OKFor(c, tag[c])

\* AC-5: every accepted tagged source commit folds to the full index of its
\* tree, built by the engine that wrote the head of its chain. Holds also
\* for tags adopted from a remote. A conflict tag carries no claim.
FoldEqualsIndex ==
    \A c \in commits : TagOK(c) => Fold(tag[c]) = Index(tree[c], Obj(tag[c]).eng)

TagTargetsExist == \A c \in commits : tag[c] # NONE => \E o \in gobj : o.id = tag[c]

\* Every graph commit object, tagged or not (for example left by a crash or
\* fetched), folds to the index of ITS OWN source commit tree. So no graph
\* commit holds working-tree content and no object was built on a foreign base.
ObjectsMatchSource ==
    \A o \in gobj : ~Forged(o.id) => Fold(o.id) = Index(tree[o.id[1]], o.eng)

\* E2 (AC-20 amended): every note on the source remote names the remote tag
\* of its own sha, so no pushed note names a graph commit the remote lacks.
\* A foreign writer can move or delete a remote tag after its note was
\* pushed; nothing locks the remote, so the claim excludes those shas.
RemoteNoteHeld ==
    \A c \in commits : rnote[c] # NONE /\ c \notin rtouched => rnote[c] = <<c, rtag[c]>>

\* The claim without the exclusion (run M21): a foreign tag move after the
\* note push breaks it, so no design can keep it.
RemoteNoteHeldStrict ==
    \A c \in commits : rnote[c] # NONE => rnote[c] = <<c, rtag[c]>>

\* Every remote note names a graph commit the remote holds, also for a
\* moved or deleted tag (objects are never deleted).
RemoteNoteObj ==
    \A c \in commits : rnote[c] # NONE => rnote[c][2] \in ObjIds(robj)

\* A push never drops a remote note of an unmoved remote tag (for example
\* one that another machine pushed after our fetch).
RemoteNoteKept ==
    [][\A c \in commits : (rnote[c] # NONE /\ c \notin rtouched' /\ rtag'[c] = rtag[c]) => rnote'[c] # NONE]_vars

\* T1 / F7: no object uses a base whose source sha is not an ancestor of
\* its own source sha (a conflict tag is never used as a base).
BaseIsAncestor ==
    \A o \in gobj : o.parent # NONE => o.parent[1] \in AncOrSelf(o.id[1])

\* T1: the only local tags that fail the rule are the ones a foreign writer
\* planted locally. giraph (hook, watcher, fetch) never adopts or writes one.
NoConflictAdopted == \A c \in commits : Conflict(c) => c \in forged

\* A graph HEAD and a WORKING base never rest on a conflict tag.
NoConflictInUse ==
    /\ \A w \in W : \E c \in commits : TagOK(c) /\ gHead[w] = tag[c]
    /\ \A w \in W : working[w] # NONE => TagOK(working[w].base)

\* F3: a note that a reader accepts always equals the tag (in every state).
\* With NoteSelfCheck a reader accepts a note only if it names commit c.
NoteAccepted(c) == note[c] # NONE /\ (NoteSelfCheck => note[c][1] = c)
NoteMirrorsTag == \A c \in commits : NoteAccepted(c) => note[c][2] = tag[c]

\* AC-8: after a completed run (no unrepaired HEAD event in w), the graph
\* HEAD of w == tag[HEAD of w].
GraphHeadSynced ==
    \A w \in W : (Quiescent /\ ~dirty[w]) => (tag[head[w]] # NONE /\ gHead[w] = tag[head[w]])

\* Strict form, without the crash allowance. Expected to FAIL (finding F4).
GraphHeadSyncedStrict ==
    \A w \in W : Quiescent => (tag[head[w]] # NONE /\ gHead[w] = tag[head[w]])

\* No lost update: a completed run is never undone by a stale watcher write.
NoStaleWorking ==
    \A w \in W : (Quiescent /\ ~dirty[w]) => (working[w] # NONE => working[w].base = head[w])

\* WORKING always holds the correct delta of its snapshot against its base.
WorkingCorrect ==
    \A w \in W : working[w] # NONE =>
        /\ tag[working[w].base] # NONE
        /\ Apply(Fold(tag[working[w].base]), working[w].delta)
              = Index(working[w].snap, working[w].eng)

\* Tags are immutable once created (AC-6: old tags stay), also on fetch.
TagImmutable == [][\A c \in Ids : tag[c] # NONE => tag'[c] = tag[c]]_vars

\* B3: giraph never deletes a git lock file it did not create; only the
\* user removes one.
GitLockKept == [][(glock /\ ~glock') => UserUnlock]_vars

\* M1: after the notes reconcile of a fetch, every local tag has its note.
ReconcileComplete == [][FetchNotes => \A c \in Ids : tag[c] # NONE => note'[c] = <<c, tag[c]>>]_vars

\* E1: a hook step for worktree x never changes the WORKING file or the
\* graph HEAD of another worktree.
HookWorktree == IF hpc = "idle" THEN Head(queue)[1] ELSE hw
HookIsolation ==
    [][HookNext => \A x \in W : x # HookWorktree =>
                      /\ working'[x] = working[x] /\ gHead'[x] = gHead[x]]_vars

\* Liveness. It assumes a watcher that eventually stays on. Without it a
\* Reset or a crash stays unrepaired until the next giraph invocation.
\* T1: a HEAD whose tag is a conflict is excluded. The conflict is
\* permanent by design (the tag keeps its value, every run fails and logs
\* it) until a user deletes the tag; no fairness assumption can repair it.
\* Revision 6: a git lock file left by a write-deadline kill (glock) is
\* excluded the same way: giraph never removes it, so only the user ends it.
Synced(w) == tag[head[w]] # NONE /\ gHead[w] = tag[head[w]] /\ WorkingCurrent(w)
EventuallySynced == \A w \in W : (<>[]won[w]) => <>[](Synced(w) \/ Conflict(head[w]) \/ glock)

\* Form without the git lock exclusion. Expected to FAIL (run M24): a
\* write-deadline kill leaves a lock file that blocks every write.
EventuallySyncedIgnoringLocks == \A w \in W : (<>[]won[w]) => <>[](Synced(w) \/ Conflict(head[w]))

\* Form without the conflict exclusion. Expected to FAIL (run M13): a
\* local foreign tag at HEAD blocks every run.
EventuallySyncedIgnoringConflicts == \A w \in W : (<>[]won[w]) => <>[]Synced(w)

\* Unconditional form. Expected to FAIL (run M8): watcher off + Reset.
EventuallySyncedNoWatcher == \A w \in W : <>[]Synced(w)
=============================================================================
