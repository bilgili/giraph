------------------------------ MODULE design ------------------------------
(***************************************************************************)
(* add-release-packaging: the cross-run protocol around one release tag T. *)
(* The job graph inside one run (check -> ci -> build -> publish) is a     *)
(* static DAG. The state that runs share is the remote tag T and the one   *)
(* GitHub release for T. People and re-runs change that state.             *)
(*                                                                         *)
(* Abstraction:                                                            *)
(*  - tagRef is the remote tag T: a commit in Shas, or none. A person can  *)
(*    delete it and push it again at any commit (PushTag, DeleteTag).      *)
(*  - run[r] is one workflow run: event, ref kind, sha (fixed at start,    *)
(*    kept by a re-run), attempt, one status per job, and the step of the  *)
(*    publish job. A slot r is never reused.                               *)
(*  - rel is the release object for T. rel.sha is the sha marker that the  *)
(*    publish job writes into the draft (release notes line "built from    *)
(*    <sha>"). rel.assets maps each target archive to the sha it was built *)
(*    from. A second create while rel exists sets h.dup: GitHub accepts    *)
(*    many drafts with one tag name.                                       *)
(*  - The publish job is NOT atomic. It is split into the GitHub calls it  *)
(*    makes: PVerify (G2, git ls-remote), PLookup (G3, list releases),     *)
(*    PBegin (create the draft or edit its marker), PUpload (one archive   *)
(*    per step), PFinal (write the marker). Other runs and people act      *)
(*    between these steps.                                                 *)
(*  - G4 (concurrency group, cancel-in-progress false): a queued run of a  *)
(*    group starts only when no run of that group is active. The start    *)
(*    order of queued runs is free; this over-approximates FIFO.           *)
(*    GHPending = TRUE is the documented GitHub rule instead: a group has  *)
(*    at most one pending run, and a new pending run cancels the old one.  *)
(*  - Under G6 (immutable releases) a run write to a published release     *)
(*    fails and has no effect, and nobody can delete the tag of a          *)
(*    published release. The model treats the marker edit like an upload; *)
(*    on GitHub that notes edit succeeds but changes only text.            *)
(*  - Human actions (push, delete, dispatch, re-run) share the budget      *)
(*    MaxHuman. HumanPublish is not budgeted and not fair.                 *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS
    Shas, MaxRuns, MaxAttempt, MaxHuman,
    Flaky,              \* check, ci, build may fail
    \* GitHub semantics and the fixes for them.
    GHPending,          \* one pending run per group; a newer one cancels it
    DispatchOwnGroup,   \* fix: dispatch runs use a group of their own
    RerunCurrentOnly,   \* fix (runbook): re-run a push run only while tag T is at its sha
    \* Guards: FALSE keeps the guard (design), TRUE is the mutant.
    NoG1,               \* publish runs only for event = push and ref kind = tag
    NoG2,               \* publish fails unless tagRef = run.sha
    NoG3,               \* upsert: look up the existing release first
    NoG4,               \* concurrency group per ref, cancel-in-progress false
    NoHumanCheck,       \* person publishes only when the marker = tagRef
    CheckSkipsDispatch, \* check has `if: event = push`
    NoMarkerLast,       \* G5 (new): clear the marker first, write it after the last upload
    NoImmutable         \* G6 (new): repository setting "immutable releases"

None     == "none"
Runs     == 1..MaxRuns
Jobs     == {"check", "ci", "build", "publish"}
Gates    == {"check", "ci", "build"}
Targets  == {"lin", "mac"}
Status   == {"pending", "ok", "fail", "skipped", "cancelled"}
Outcomes == IF Flaky THEN {"ok", "fail"} ELSE {"ok"}
NoAssets == [t \in Targets |-> None]
NoRel    == [st |-> None, sha |-> None, assets |-> NoAssets]
NoRun    == [st |-> "unused", ev |-> "push", rk |-> "tag", sha |-> None, att |-> 0,
             job |-> [j \in Jobs |-> "pending"], ps |-> 0, seen |-> None, tk |-> 0]
NoHist   == [dup |-> FALSE, pubWrote |-> FALSE, dispWrote |-> FALSE, ungated |-> FALSE,
             pubTagBad |-> FALSE, pubAssetsBad |-> FALSE, stale |-> FALSE]

VARIABLES tagRef, run, rel, budget, h
vars == <<tagRef, run, rel, budget, h>>

Sym == Permutations(Shas)

Init ==
    /\ tagRef = None
    /\ run = [r \in Runs |-> NoRun]
    /\ rel = NoRel
    /\ budget = MaxHuman
    /\ h = NoHist

Exists    == rel.st /= None
Published == rel.st = "published"
Complete(s) == s /= None /\ \A t \in Targets : rel.assets[t] = s
Group(x)  == IF x.rk = "branch" THEN "branch"
             ELSE IF DispatchOwnGroup /\ x.ev = "dispatch" THEN "dtag" ELSE "tag"
ActiveIn(rs, g) == \E q \in Runs : rs[q].st = "active" /\ Group(rs[q]) = g

\* A run enters its group. GHPending: if a run of the group is active, a
\* pending run of the group is cancelled and the new run takes its place.
Enq(rs, r) ==
    [q \in Runs |->
        IF /\ GHPending /\ q /= r /\ rs[q].st = "queued"
           /\ Group(rs[q]) = Group(rs[r]) /\ ActiveIn(rs, Group(rs[r]))
        THEN [rs[q] EXCEPT !.st = "done",
                           !.job = [j \in Jobs |-> IF rs[q].job[j] = "pending"
                                                   THEN "cancelled" ELSE rs[q].job[j]]]
        ELSE rs[q]]

Free     == {i \in Runs : run[i].st = "unused"}
NextSlot == CHOOSE i \in Free : \A k \in Free : i <= k
\* Queue ticket: every enqueue is a budgeted human action, so the used
\* budget orders the queue (FIFO) without one more variable.
Ticket   == MaxHuman - budget
NewRun(ev, rk, s) == [NoRun EXCEPT !.st = "queued", !.ev = ev, !.rk = rk, !.sha = s, !.att = 1,
                                   !.tk = Ticket]

-----------------------------------------------------------------------------
(* People (budgeted).                                                      *)

Use == budget > 0 /\ budget' = budget - 1

\* git push origin T: the push event starts a run at the tagged commit.
PushTag(s) ==
    /\ tagRef = None /\ Free /= {} /\ Use
    /\ tagRef' = s
    /\ run' = LET i == NextSlot IN Enq([run EXCEPT ![i] = NewRun("push", "tag", s)], i)
    /\ UNCHANGED <<rel, h>>

\* git push origin :T. G6: the tag of a published immutable release is locked.
DeleteTag ==
    /\ tagRef /= None /\ Use
    /\ NoImmutable \/ ~Published
    /\ tagRef' = None
    /\ UNCHANGED <<run, rel, h>>

\* workflow_dispatch on the tag ref (sha = where T points now) or on a branch.
Dispatch(k, s) ==
    /\ Free /= {} /\ Use
    /\ k = "tag" => tagRef = s
    /\ run' = LET i == NextSlot IN Enq([run EXCEPT ![i] = NewRun("dispatch", k, s)], i)
    /\ UNCHANGED <<tagRef, rel, h>>

\* "Re-run failed jobs": same sha, attempt + 1, every job that is not ok runs again.
Rerun(r) ==
    /\ run[r].st = "done" /\ run[r].att < MaxAttempt /\ Use
    /\ \E j \in Jobs : run[r].job[j] \in {"fail", "cancelled"}
    /\ RerunCurrentOnly => (run[r].ev = "dispatch" \/ run[r].sha = tagRef)
    /\ LET x == run[r]
           y == [x EXCEPT !.st = "queued", !.att = x.att + 1, !.ps = 0, !.seen = None, !.tk = Ticket,
                          !.job = [j \in Jobs |-> IF x.job[j] = "ok" THEN "ok" ELSE "pending"]]
       IN run' = Enq([run EXCEPT ![r] = y], r)
    /\ UNCHANGED <<tagRef, rel, h>>

\* The person reads the draft and presses publish. The check: the marker in
\* the draft equals the commit of T now. GitHub creates a missing tag at the
\* target of the draft (unknown here: any sha).
HumanPublish ==
    /\ rel.st = "draft"
    /\ NoHumanCheck \/ (tagRef /= None /\ rel.sha = tagRef)
    /\ rel' = [rel EXCEPT !.st = "published"]
    /\ h' = [h EXCEPT !.pubTagBad = @ \/ tagRef = None \/ rel.sha /= tagRef,
                      !.pubAssetsBad = @ \/ ~Complete(rel.sha)]
    /\ IF tagRef = None THEN \E s \in Shas : tagRef' = s ELSE UNCHANGED tagRef
    /\ UNCHANGED <<run, budget>>

-----------------------------------------------------------------------------
(* Runs (fair).                                                            *)

\* G4: the group is free and r is the oldest queued run of its group (FIFO).
Start(r) ==
    /\ run[r].st = "queued"
    /\ \/ NoG4
       \/ /\ ~ActiveIn(run, Group(run[r]))
          /\ ~\E q \in Runs : /\ run[q].st = "queued" /\ Group(run[q]) = Group(run[r])
                              /\ run[q].tk < run[r].tk
    /\ run' = [run EXCEPT ![r].st = "active"]
    /\ UNCHANGED <<tagRef, rel, budget, h>>

Act(r) == run[r].st = "active"

\* check: on dispatch it only reads the version, so it runs for both events.
JCheck(r) ==
    /\ Act(r) /\ run[r].job.check = "pending"
    /\ IF CheckSkipsDispatch /\ run[r].ev = "dispatch"
       THEN run' = [run EXCEPT ![r].job.check = "skipped"]
       ELSE \E o \in Outcomes : run' = [run EXCEPT ![r].job.check = o]
    /\ UNCHANGED <<tagRef, rel, budget, h>>

\* Job j needs job d. A job whose need did not succeed is skipped.
JDep(r, j, d) ==
    /\ Act(r) /\ run[r].job[j] = "pending" /\ run[r].job[d] /= "pending"
    /\ IF run[r].job[d] /= "ok"
       THEN run' = [run EXCEPT ![r].job[j] = "skipped"]
       ELSE \E o \in Outcomes : run' = [run EXCEPT ![r].job[j] = o]
    /\ UNCHANGED <<tagRef, rel, budget, h>>

G1(x) == x.ev = "push" /\ x.rk = "tag"
PubReady(r) == Act(r) /\ run[r].job.publish = "pending" /\ run[r].job.build /= "pending"
EndPub(r, s) == run' = [run EXCEPT ![r].job.publish = s, ![r].st = "done", ![r].ps = 0, ![r].seen = None]
\* G6: a write to a published release fails and changes nothing.
Blocked == Published /\ ~NoImmutable
Gated(x) == \A g \in Gates : x.job[g] = "ok"
\* The finished write of run r is fresh when T is at its sha, T is absent,
\* or another push run for the current T is queued or active and will
\* overwrite it.
Fresh(r) == \/ tagRef \in {None, run[r].sha}
            \/ \E q \in Runs \ {r} : /\ run[q].st \in {"queued", "active"}
                                     /\ run[q].ev = "push" /\ run[q].sha = tagRef

PSkip(r) ==
    /\ PubReady(r)
    /\ run[r].job.build /= "ok" \/ (~G1(run[r]) /\ ~NoG1)
    /\ EndPub(r, "skipped")
    /\ UNCHANGED <<tagRef, rel, budget, h>>

\* G2: git ls-remote origin refs/tags/T^{} must equal the sha of the run.
PVerify(r) ==
    /\ PubReady(r) /\ run[r].job.build = "ok" /\ (G1(run[r]) \/ NoG1) /\ run[r].ps = 0
    /\ IF NoG2 \/ tagRef = run[r].sha
       THEN run' = [run EXCEPT ![r].ps = 1]
       ELSE EndPub(r, "fail")
    /\ UNCHANGED <<tagRef, rel, budget, h>>

\* G3: list the releases of T. Published: fail. Draft: reuse it. None: create.
PLookup(r) ==
    /\ PubReady(r) /\ run[r].ps = 1
    /\ CASE NoG3      -> run' = [run EXCEPT ![r].ps = 2, ![r].seen = None]
         [] Published -> EndPub(r, "fail")
         [] OTHER     -> run' = [run EXCEPT ![r].ps = 2, ![r].seen = IF Exists THEN "draft" ELSE None]
    /\ UNCHANGED <<tagRef, rel, budget, h>>

\* Create the draft, or edit the marker of the draft found. G5: the marker
\* is cleared here and written only in PFinal.
PBegin(r) ==
    /\ PubReady(r) /\ run[r].ps = 2
    /\ LET x    == run[r]
           mark == IF NoMarkerLast THEN x.sha ELSE None
       IN IF x.seen = None
          THEN /\ rel' = [st |-> "draft", sha |-> mark, assets |-> NoAssets]
               /\ h' = [h EXCEPT !.dup = @ \/ Exists, !.ungated = @ \/ ~Gated(x),
                                 !.dispWrote = @ \/ x.ev = "dispatch"]
               /\ run' = [run EXCEPT ![r].ps = 3]
          ELSE IF Blocked
          THEN EndPub(r, "fail") /\ UNCHANGED <<rel, h>>
          ELSE /\ rel' = [rel EXCEPT !.sha = mark]
               /\ h' = [h EXCEPT !.pubWrote = @ \/ Published, !.ungated = @ \/ ~Gated(x),
                                 !.dispWrote = @ \/ x.ev = "dispatch"]
               /\ run' = [run EXCEPT ![r].ps = 3]
    /\ UNCHANGED <<tagRef, budget>>

\* gh release upload --clobber: one archive per step (ps 3 = lin, ps 4 = mac).
PUpload(r) ==
    /\ PubReady(r) /\ run[r].ps \in {3, 4}
    /\ IF Blocked
       THEN EndPub(r, "fail") /\ UNCHANGED <<rel, h>>
       ELSE LET t == IF run[r].ps = 3 THEN "lin" ELSE "mac" IN
            /\ rel' = [rel EXCEPT !.assets[t] = run[r].sha]
            /\ h' = [h EXCEPT !.pubWrote = @ \/ Published]
            /\ run' = [run EXCEPT ![r].ps = @ + 1]
    /\ UNCHANGED <<tagRef, budget>>

\* G5: write the marker after the last upload. Without G5 nothing is left to write.
PFinal(r) ==
    /\ PubReady(r) /\ run[r].ps = 5
    /\ IF NoMarkerLast
       THEN /\ h' = [h EXCEPT !.stale = @ \/ ~Fresh(r)]
            /\ EndPub(r, "ok") /\ UNCHANGED rel
       ELSE IF Blocked
       THEN EndPub(r, "fail") /\ UNCHANGED <<rel, h>>
       ELSE /\ rel' = [rel EXCEPT !.sha = run[r].sha]
            /\ h' = [h EXCEPT !.pubWrote = @ \/ Published, !.stale = @ \/ ~Fresh(r)]
            /\ EndPub(r, "ok")
    /\ UNCHANGED <<tagRef, budget>>

Work(r) == JCheck(r) \/ JDep(r, "ci", "check") \/ JDep(r, "build", "ci")
           \/ PSkip(r) \/ PVerify(r) \/ PLookup(r) \/ PBegin(r) \/ PUpload(r) \/ PFinal(r)

Human == \/ \E s \in Shas : PushTag(s)
         \/ DeleteTag
         \/ \E k \in {"tag", "branch"}, s \in Shas : Dispatch(k, s)
         \/ \E r \in Runs : Rerun(r)
         \/ HumanPublish

Next == Human \/ \E r \in Runs : Start(r) \/ Work(r)

\* Runs progress; queued runs start when their group frees (strong fairness,
\* because the group is free only now and then). People are not fair.
Fairness == \A r \in Runs : SF_vars(Start(r)) /\ WF_vars(Work(r))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* Properties.                                                             *)

TypeOK ==
    /\ tagRef \in Shas \cup {None}
    /\ budget \in 0..MaxHuman
    /\ \A r \in Runs :
          /\ run[r].st \in {"unused", "queued", "active", "done"}
          /\ run[r].ev \in {"push", "dispatch"} /\ run[r].rk \in {"tag", "branch"}
          /\ run[r].sha \in Shas \cup {None} /\ run[r].att \in 0..MaxAttempt
          /\ \A j \in Jobs : run[r].job[j] \in Status
          /\ run[r].ps \in 0..5 /\ run[r].seen \in {None, "draft"} /\ run[r].tk \in 0..MaxHuman
    /\ rel.st \in {None, "draft", "published"}
    /\ rel.sha \in Shas \cup {None}
    /\ \A t \in Targets : rel.assets[t] \in Shas \cup {None}

\* Every write to rel came from a run whose check, ci, build were ok.
NoUngatedRelease == ~h.ungated
\* No second release object for T (no second create while one exists).
OneReleasePerTag == ~h.dup
\* Refined: when the marker is set, every archive exists and comes from it.
AssetsMatchDraft == rel.sha /= None => Complete(rel.sha)
\* Refined from "rel.sha = tagRef at the write": a stale run never has the
\* last word (see Fresh).
NoStaleLastWrite == ~h.stale
\* At publication the marker equals the commit of T.
PublishedMatchesTag == ~h.pubTagBad
\* New: at publication every archive exists and comes from the marker sha.
PublishedComplete == ~h.pubAssetsBad
\* Once published, no run writes rel again.
PublishedImmutable == ~h.pubWrote
\* New: T keeps pointing at the commit of the published release.
PublishedTagStable == Published => tagRef = rel.sha
\* A dispatch run never writes rel and never ends with publish = ok.
DispatchNeverPublishes ==
    /\ ~h.dispWrote
    /\ \A r \in Runs : run[r].ev = "dispatch" => run[r].job.publish /= "ok"

Live(r)     == run[r].st \in {"queued", "active"}
Failed(r)   == \E g \in Gates : run[r].job[g] = "fail"
Released(s) == Exists /\ rel.sha = s /\ Complete(s)

\* L1: a push run on a stable tag leaves a complete release (draft or
\* published) for its sha, unless one of its gate jobs fails.
L1 == \A r \in Runs :
        [](Live(r) /\ run[r].ev = "push"
           => <>(Released(run[r].sha) \/ tagRef /= run[r].sha \/ Failed(r)))

\* L2: a dry run reaches build = ok unless a gate job fails. A skipped
\* check is no excuse.
L2 == \A r \in Runs :
        [](Live(r) /\ run[r].ev = "dispatch" => <>(run[r].job.build = "ok" \/ Failed(r)))
=============================================================================
