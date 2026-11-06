------------------------------ MODULE design ------------------------------
(***************************************************************************)
(* gitlab-release-pipeline: the cross-run protocol of add-release-packaging *)
(* (archive/2026-10-30-add-release-packaging/design.tla), extended with     *)
(*  D1: two remotes. tag["gh"] is tag T on GitHub, tag["gl"] is tag T on    *)
(*      GitLab. One local `git push` (two push URLs) reaches any non-empty *)
(*      subset of the remotes when Split; both when ~Split. A push never    *)
(*      moves an existing tag (no force; GitLab protects the v tags). Delete *)
(*      reaches any non-empty subset too. A tag move = delete + push.      *)
(*      A push that creates T on GitLab starts a GitLab pipeline (src gl)  *)
(*      at that commit (CI_COMMIT_SHA).                                    *)
(*  D2: the GitHub release workflow does not publish (GHPublishes = FALSE).*)
(*      GitLab pipelines start at once (no run-level queue); only the      *)
(*      publish job holds `resource_group: release` (lock), unordered.     *)
(*      GHPublishes = TRUE is the counterfactual: a GitHub tag push also   *)
(*      starts a GitHub run, serialised only among GitHub runs (old G4).   *)
(*  D7: the GitLab publish job checks tag["gh"] = GITHUB_SHA (= gsha, set  *)
(*      to CI_COMMIT_SHA). D7Mode "none" drops it; "gitlab" checks the     *)
(*      tag of the remote that started the pipeline instead.               *)
(*  VarOverride: a pipeline variable (push option ci.variable) sets        *)
(*      GITHUB_SHA to any commit; the build still uses CI_COMMIT_SHA.      *)
(*  HumanRemote: the remote whose tag the person compares with the marker. *)
(* The release object, its marker (G5), immutability (G6), and the split   *)
(* publish job (G2 = D7, G3, G5 steps) are as in the archived model.       *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS
    Shas, MaxRuns, MaxAttempt, MaxHuman,
    Flaky,
    Split,          \* D1: a push or delete can reach one remote and miss the other
    GHPublishes,    \* counterfactual: D2 not applied
    D7Mode,         \* "github" (design), "none", "gitlab"
    NoRG,           \* mutant: no resource_group on the GitLab publish job
    VarOverride,    \* mutant: GITHUB_SHA can differ from the built commit
    HumanRemote,    \* "gh" (design: git ls-remote of the GitHub fetch URL) or "gl"
    TagAtMarker,    \* GitHub creates a missing tag at the marker commit (target_commitish)
                    \* instead of at any commit (the archived over-approximation)
    NoG1, NoG3, NoHumanCheck, NoMarkerLast, NoImmutable

None     == "none"
Remotes  == {"gh", "gl"}
Runs     == 1..MaxRuns
Jobs     == {"check", "ci", "build", "publish"}
Gates    == {"check", "ci", "build"}
Targets  == {"lin", "mac"}
Status   == {"pending", "ok", "fail", "skipped", "cancelled"}
Outcomes == IF Flaky THEN {"ok", "fail"} ELSE {"ok"}
NoAssets == [t \in Targets |-> None]
NoRel    == [st |-> None, sha |-> None, assets |-> NoAssets]
NoRun    == [st |-> "unused", src |-> "gl", ev |-> "push", rk |-> "tag", sha |-> None,
             gsha |-> None, att |-> 0, job |-> [j \in Jobs |-> "pending"], ps |-> 0,
             seen |-> None, tk |-> 0]
NoHist   == [dup |-> FALSE, pubWrote |-> FALSE, dispWrote |-> FALSE, ungated |-> FALSE,
             pubTagBad |-> FALSE, pubAssetsBad |-> FALSE, stale |-> FALSE]

VARIABLES tag, run, rel, lock, budget, h
vars == <<tag, run, rel, lock, budget, h>>

Sym == Permutations(Shas)

Init ==
    /\ tag = [x \in Remotes |-> None]
    /\ run = [r \in Runs |-> NoRun]
    /\ rel = NoRel
    /\ lock = 0
    /\ budget = MaxHuman
    /\ h = NoHist

Exists      == rel.st /= None
Published   == rel.st = "published"
Complete(s) == s /= None /\ \A t \in Targets : rel.assets[t] = s
Live(r)     == run[r].st \in {"queued", "active"}

Free  == {i \in Runs : run[i].st = "unused"}
Slot1 == CHOOSE i \in Free : \A k \in Free : i <= k
Slot2 == CHOOSE i \in Free \ {Slot1} : \A k \in Free \ {Slot1} : i <= k
Ticket == MaxHuman - budget
NewRun(src, ev, rk, s, g) ==
    [NoRun EXCEPT !.st = IF src = "gl" THEN "active" ELSE "queued", !.src = src,
                  !.ev = ev, !.rk = rk, !.sha = s, !.gsha = g, !.att = 1, !.tk = Ticket]

-----------------------------------------------------------------------------
(* People (budgeted).                                                      *)

Use == budget > 0 /\ budget' = budget - 1

Reach   == IF Split THEN (SUBSET Remotes) \ {{}} ELSE {Remotes}
GShas(s) == IF VarOverride THEN Shas ELSE {s}

\* git push origin T (two push URLs). Each reached remote without T gets T at s.
PushTag(s, R, g) ==
    LET New   == {x \in R : tag[x] = None}
        glRun == "gl" \in New
        ghRun == GHPublishes /\ "gh" \in New
        n     == (IF glRun THEN 1 ELSE 0) + (IF ghRun THEN 1 ELSE 0)
    IN
    /\ New /= {} /\ Cardinality(Free) >= n /\ Use
    /\ tag' = [x \in Remotes |-> IF x \in New THEN s ELSE tag[x]]
    /\ run' = CASE glRun /\ ghRun ->
                     [run EXCEPT ![Slot1] = NewRun("gl", "push", "tag", s, g),
                                 ![Slot2] = NewRun("gh", "push", "tag", s, s)]
                [] glRun -> [run EXCEPT ![Slot1] = NewRun("gl", "push", "tag", s, g)]
                [] ghRun -> [run EXCEPT ![Slot1] = NewRun("gh", "push", "tag", s, s)]
                [] OTHER -> run
    /\ UNCHANGED <<rel, lock, h>>

\* git push origin :T (or the GitLab UI for a protected tag). G6 locks the
\* GitHub tag of a published release.
CanDel(x) == tag[x] /= None /\ (x = "gh" => (NoImmutable \/ ~Published))
DeleteTag(R) ==
    /\ \E x \in R : CanDel(x)
    /\ Use
    /\ tag' = [x \in Remotes |-> IF x \in R /\ CanDel(x) THEN None ELSE tag[x]]
    /\ UNCHANGED <<run, rel, lock, h>>

\* A web pipeline on GitLab: on the tag ref (at the GitLab tag) or on a branch.
Dispatch(k, s) ==
    /\ Free /= {} /\ Use
    /\ k = "tag" => tag["gl"] = s
    /\ run' = [run EXCEPT ![Slot1] = NewRun("gl", "dispatch", k, s, s)]
    /\ UNCHANGED <<tag, rel, lock, h>>

\* Retry the failed jobs: same commit, attempt + 1, every job that is not ok again.
Rerun(r) ==
    /\ run[r].st = "done" /\ run[r].att < MaxAttempt /\ Use
    /\ \E j \in Jobs : run[r].job[j] \in {"fail", "cancelled"}
    /\ LET x == run[r]
       IN run' = [run EXCEPT ![r] =
                    [x EXCEPT !.st = IF x.src = "gl" THEN "active" ELSE "queued",
                              !.att = x.att + 1, !.ps = 0, !.seen = None, !.tk = Ticket,
                              !.job = [j \in Jobs |-> IF x.job[j] = "ok" THEN "ok" ELSE "pending"]]]
    /\ UNCHANGED <<tag, rel, lock, h>>

\* The person publishes the draft when the marker equals the tag on HumanRemote.
\* The release lives on GitHub, so the result is judged against tag["gh"].
HumanPublish ==
    /\ rel.st = "draft"
    /\ NoHumanCheck \/ (tag[HumanRemote] /= None /\ rel.sha = tag[HumanRemote])
    /\ rel' = [rel EXCEPT !.st = "published"]
    /\ h' = [h EXCEPT !.pubTagBad = @ \/ tag["gh"] = None \/ rel.sha /= tag["gh"],
                      !.pubAssetsBad = @ \/ ~Complete(rel.sha)]
    /\ IF tag["gh"] = None THEN \E s \in (IF TagAtMarker /\ rel.sha /= None THEN {rel.sha} ELSE Shas) :
                                  tag' = [tag EXCEPT !["gh"] = s]
                           ELSE UNCHANGED tag
    /\ UNCHANGED <<run, lock, budget>>

-----------------------------------------------------------------------------
(* Runs (fair).                                                            *)

\* Only GitHub runs queue (old G4: one group, FIFO by ticket). GitLab pipelines start at once.
Start(r) ==
    /\ run[r].st = "queued"
    /\ ~\E q \in Runs : run[q].st = "active" /\ run[q].src = "gh"
    /\ ~\E q \in Runs : run[q].st = "queued" /\ run[q].src = "gh" /\ run[q].tk < run[r].tk
    /\ run' = [run EXCEPT ![r].st = "active"]
    /\ UNCHANGED <<tag, rel, lock, budget, h>>

Act(r) == run[r].st = "active"

JCheck(r) ==
    /\ Act(r) /\ run[r].job.check = "pending"
    /\ \E o \in Outcomes : run' = [run EXCEPT ![r].job.check = o]
    /\ UNCHANGED <<tag, rel, lock, budget, h>>

JDep(r, j, d) ==
    /\ Act(r) /\ run[r].job[j] = "pending" /\ run[r].job[d] /= "pending"
    /\ IF run[r].job[d] /= "ok"
       THEN run' = [run EXCEPT ![r].job[j] = "skipped"]
       ELSE \E o \in Outcomes : run' = [run EXCEPT ![r].job[j] = o]
    /\ UNCHANGED <<tag, rel, lock, budget, h>>

\* G1: CI_PIPELINE_SOURCE == "push" and a tag (GitLab); event push of a tag (GitHub).
G1(x)       == x.ev = "push" /\ x.rk = "tag"
RG(r)       == run[r].src = "gl" /\ ~NoRG
PubReady(r) == Act(r) /\ run[r].job.publish = "pending" /\ run[r].job.build /= "pending"
EndPub(r, s) ==
    /\ run' = [run EXCEPT ![r].job.publish = s, ![r].st = "done", ![r].ps = 0, ![r].seen = None]
    /\ lock' = IF lock = r THEN 0 ELSE lock
Blocked  == Published /\ ~NoImmutable
Gated(x) == \A g \in Gates : x.job[g] = "ok"
\* The finished write of run r is fresh when the GitHub tag is at its marker,
\* is absent, or a live push run for the current GitHub tag will overwrite it.
Fresh(r) == \/ tag["gh"] \in {None, run[r].gsha}
            \/ \E q \in Runs \ {r} : /\ Live(q) /\ run[q].ev = "push"
                                     /\ run[q].gsha = tag["gh"]

PSkip(r) ==
    /\ PubReady(r)
    /\ run[r].job.build /= "ok" \/ (~G1(run[r]) /\ ~NoG1)
    /\ EndPub(r, "skipped")
    /\ UNCHANGED <<tag, rel, budget, h>>

\* The job waits for the resource group, then G2/D7 (GET commits/refs/tags/T on GitHub).
TagCheck(r) ==
    CASE run[r].src = "gh"   -> tag["gh"] = run[r].gsha
      [] D7Mode = "github"   -> tag["gh"] = run[r].gsha
      [] D7Mode = "gitlab"   -> tag["gl"] = run[r].gsha
      [] OTHER               -> TRUE
PVerify(r) ==
    /\ PubReady(r) /\ run[r].job.build = "ok" /\ (G1(run[r]) \/ NoG1) /\ run[r].ps = 0
    /\ RG(r) => lock = 0
    /\ IF TagCheck(r)
       THEN /\ run' = [run EXCEPT ![r].ps = 1]
            /\ lock' = IF RG(r) THEN r ELSE lock
       ELSE EndPub(r, "fail")
    /\ UNCHANGED <<tag, rel, budget, h>>

PLookup(r) ==
    /\ PubReady(r) /\ run[r].ps = 1
    /\ CASE NoG3      -> run' = [run EXCEPT ![r].ps = 2, ![r].seen = None] /\ UNCHANGED lock
         [] Published -> EndPub(r, "fail")
         [] OTHER     -> run' = [run EXCEPT ![r].ps = 2, ![r].seen = IF Exists THEN "draft" ELSE None]
                         /\ UNCHANGED lock
    /\ UNCHANGED <<tag, rel, budget, h>>

PBegin(r) ==
    /\ PubReady(r) /\ run[r].ps = 2
    /\ LET x    == run[r]
           mark == IF NoMarkerLast THEN x.gsha ELSE None
       IN IF x.seen = None
          THEN /\ rel' = [st |-> "draft", sha |-> mark, assets |-> NoAssets]
               /\ h' = [h EXCEPT !.dup = @ \/ Exists, !.ungated = @ \/ ~Gated(x),
                                 !.dispWrote = @ \/ x.ev = "dispatch"]
               /\ run' = [run EXCEPT ![r].ps = 3]
               /\ UNCHANGED lock
          ELSE IF Blocked
          THEN EndPub(r, "fail") /\ UNCHANGED <<rel, h>>
          ELSE /\ rel' = [rel EXCEPT !.sha = mark]
               /\ h' = [h EXCEPT !.pubWrote = @ \/ Published, !.ungated = @ \/ ~Gated(x),
                                 !.dispWrote = @ \/ x.ev = "dispatch"]
               /\ run' = [run EXCEPT ![r].ps = 3]
               /\ UNCHANGED lock
    /\ UNCHANGED <<tag, budget>>

\* Upload one archive per step. The archive comes from the built commit (sha).
PUpload(r) ==
    /\ PubReady(r) /\ run[r].ps \in {3, 4}
    /\ IF Blocked
       THEN EndPub(r, "fail") /\ UNCHANGED <<rel, h>>
       ELSE LET t == IF run[r].ps = 3 THEN "lin" ELSE "mac" IN
            /\ rel' = [rel EXCEPT !.assets[t] = run[r].sha]
            /\ h' = [h EXCEPT !.pubWrote = @ \/ Published]
            /\ run' = [run EXCEPT ![r].ps = @ + 1]
            /\ UNCHANGED lock
    /\ UNCHANGED <<tag, budget>>

\* G5: the marker (GITHUB_SHA) is the last write.
PFinal(r) ==
    /\ PubReady(r) /\ run[r].ps = 5
    /\ IF NoMarkerLast
       THEN /\ h' = [h EXCEPT !.stale = @ \/ ~Fresh(r)]
            /\ EndPub(r, "ok") /\ UNCHANGED rel
       ELSE IF Blocked
       THEN EndPub(r, "fail") /\ UNCHANGED <<rel, h>>
       ELSE /\ rel' = [rel EXCEPT !.sha = run[r].gsha]
            /\ h' = [h EXCEPT !.pubWrote = @ \/ Published, !.stale = @ \/ ~Fresh(r)]
            /\ EndPub(r, "ok")
    /\ UNCHANGED <<tag, budget>>

Work(r) == JCheck(r) \/ JDep(r, "ci", "check") \/ JDep(r, "build", "ci")
           \/ PSkip(r) \/ PVerify(r) \/ PLookup(r) \/ PBegin(r) \/ PUpload(r) \/ PFinal(r)

Human == \/ \E s \in Shas, R \in Reach : \E g \in GShas(s) : PushTag(s, R, g)
         \/ \E R \in Reach : DeleteTag(R)
         \/ \E k \in {"tag", "branch"}, s \in Shas : Dispatch(k, s)
         \/ \E r \in Runs : Rerun(r)
         \/ HumanPublish

Next == Human \/ \E r \in Runs : Start(r) \/ Work(r)

\* Strong fairness on Work: the resource group frees only now and then.
Fairness == \A r \in Runs : SF_vars(Start(r)) /\ SF_vars(Work(r))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* Properties.                                                             *)

TypeOK ==
    /\ tag \in [Remotes -> Shas \cup {None}]
    /\ lock \in 0..MaxRuns   \* 0: free
    /\ budget \in 0..MaxHuman
    /\ \A r \in Runs :
          /\ run[r].st \in {"unused", "queued", "active", "done"}
          /\ run[r].src \in {"gh", "gl"}
          /\ run[r].ev \in {"push", "dispatch"} /\ run[r].rk \in {"tag", "branch"}
          /\ run[r].sha \in Shas \cup {None} /\ run[r].gsha \in Shas \cup {None}
          /\ run[r].att \in 0..MaxAttempt
          /\ \A j \in Jobs : run[r].job[j] \in Status
          /\ run[r].ps \in 0..5 /\ run[r].seen \in {None, "draft"} /\ run[r].tk \in 0..MaxHuman
    /\ rel.st \in {None, "draft", "published"}
    /\ rel.sha \in Shas \cup {None}
    /\ \A t \in Targets : rel.assets[t] \in Shas \cup {None}

\* The headline safety property: a published release holds only archives built
\* from the commit that its GitHub tag names, and it has all of them.
PublishedFromTag == Published => (tag["gh"] = rel.sha /\ Complete(rel.sha))

NoUngatedRelease    == ~h.ungated
OneReleasePerTag    == ~h.dup
AssetsMatchDraft    == rel.sha /= None => Complete(rel.sha)
NoStaleLastWrite    == ~h.stale
PublishedMatchesTag == ~h.pubTagBad
PublishedComplete   == ~h.pubAssetsBad
PublishedImmutable  == ~h.pubWrote
PublishedTagStable  == Published => tag["gh"] = rel.sha
DispatchNeverPublishes ==
    /\ ~h.dispWrote
    /\ \A r \in Runs : run[r].ev = "dispatch" => run[r].job.publish /= "ok"
\* Only one publish job at a time holds the resource group.
OnePublisher == \A r, q \in Runs :
    (r /= q /\ run[r].ps > 0 /\ run[q].ps > 0) => ~(RG(r) /\ RG(q))

Failed(r)   == \E g \in Gates : run[r].job[g] = "fail"
Released(s) == Exists /\ rel.sha = s /\ Complete(s)

\* L1: a GitLab push pipeline leaves a complete release for its commit, unless a
\* gate job fails or the GitHub tag does not name that commit.
L1 == \A r \in Runs :
        [](Live(r) /\ run[r].ev = "push" /\ run[r].src = "gl"
           => <>(Released(run[r].sha) \/ tag["gh"] /= run[r].sha \/ Failed(r)))

\* L2: a web pipeline reaches build = ok unless a gate job fails.
L2 == \A r \in Runs :
        [](Live(r) /\ run[r].ev = "dispatch" => <>(run[r].job.build = "ok" \/ Failed(r)))
=============================================================================
