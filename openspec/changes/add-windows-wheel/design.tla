------------------------------ MODULE design ------------------------------
(* publish-uv-wheels: publish.sh of publish-gitlab-release plus step 4b of  *)
(* D7 (wheels to the PyPI registry of the project), with people and other   *)
(* job tokens acting between the calls.                                     *)
(* Facts kept from publish-gitlab-release (GitLab 19.x):                    *)
(*  - Releases create: existing tag is used, ref ignored; release sha :=    *)
(*    tag commit at create time; 409 if one exists; 422 without a tag.      *)
(*  - Deleting a tag deletes its release.                                    *)
(*  - Generic upload: duplicates allowed by default; newest file wins.      *)
(* Facts of the PyPI registry (probe of 2026-11-14, design.md Context):     *)
(*  - A second upload of a file name answers 400, whatever its bytes.       *)
(*  - The simple index lists each file with #sha256=<digest>; for a         *)
(*    package the project does not hold it answers 302 to pypi.org          *)
(*    (forwarding on) or 404 (forwarding off). Both are "absent" here; the  *)
(*    script never follows the redirect.                                     *)
(* Wheel bytes are a build id: every pipeline builds new bytes (worst case),*)
(* a retried build job builds new bytes again, a retried publish job reuses *)
(* the artifacts of its pipeline. Digest equality = bytes equality.         *)
(* One wheel step = read the index, then skip / fail / upload. Folding the  *)
(* read and the upload is sound: a write by anyone between them makes the   *)
(* upload answer 400, the same "fail" this step already offers.             *)
(* add-windows-wheel (design review): a copy of the archived model of       *)
(* publish-uv-wheels with the target count as the constant NTargets. Each   *)
(* target has one archive (step 4) and one wheel (step 4b), so NTargets = 3 *)
(* is the release of add-windows-wheel and NTargets = 2 is the archived     *)
(* model (same states). Probe = TRUE only marks the skip of step 4b for the *)
(* witness configurations; with Probe = FALSE the field stays FALSE.        *)
EXTENDS Naturals, FiniteSets, Sequences, TLC

CONSTANTS NTargets,      \* add-windows-wheel: targets = archives = wheels (2 before, 3 now)
          Probe,         \* add-windows-wheel: record the skip of step 4b in run[r].skip
          Shas, MaxRuns, MaxAttempt, MaxHuman,
          PostVerify,    \* step 7: compare commit.id of the create answer with the run commit
          DupAllowed,    \* generic duplicates allowed (GitLab default TRUE)
          GetBeforePut,  \* generic: GET each file first (not in the design)
          Rogue,         \* another job token of the project PUTs a generic file
          Retag,         \* a maintainer deletes the protected tag in the UI and pushes it again
          Recheck,       \* step 5 (second tag read)
          \* ---- new for step 4b ----
          DigestCmp,     \* D7.2: a link with the name and another digest fails (else: any link = skip)
          SkipSame,      \* D7.2: a link with the name and the same digest skips (else: upload -> 400)
          WheelCheckAt3, \* PROPOSED: the green path of step 3 (and of the 409 re-read) also needs
                         \* the index to hold all wheels with the digests of the run; else fail, no write
          Manual,        \* a person creates the release in the UI (actor of the prior model)
          DelAnyTime,    \* a person deletes the PyPI version while no publish job runs, also when a
                         \* release exists (else: only the documented recovery, with no release)
          Rebuild,       \* a person retries a build job between publish attempts: new wheel bytes
          RoguePypi      \* another job token uploads a wheel: a free name of this run, or another name

None    == "none"
Targets == 1..NTargets               \* 1 = lin, 2 = mac, 3 = win
Runs    == 1..MaxRuns
Evil    == 2 * MaxRuns + 1           \* bytes of a rogue wheel
Bytes   == 0..Evil                   \* 0 = no file of that name in the registry
NoRel   == [ex |-> FALSE, commit |-> None, note |-> None, wb |-> 0]
UpS(t)  == "up" \o ToString(t)       \* step 4, the archive of target t ("up1", "up2", ...)
WhS(t)  == "wh" \o ToString(t)       \* step 4b, the wheel of target t ("wh1", "wh2", ...)
UpSteps == {UpS(t) : t \in Targets}
WhSteps == {WhS(t) : t \in Targets}
Steps   == {"unused", "wait", "chk", "read", "chk2", "create", "reread", "ok", "fail"}
           \cup UpSteps \cup WhSteps
Order   == <<"chk", "read">> \o [i \in Targets |-> UpS(i)] \o [i \in Targets |-> WhS(i)]
           \o (IF Recheck THEN <<"chk2">> ELSE <<>>) \o <<"create">>

VARIABLES tag, rel, reg, run, lock, budget, h, pypi, foreign
vars == <<tag, rel, reg, run, lock, budget, h, pypi, foreign>>

Init ==
    /\ tag = None
    /\ rel = NoRel
    /\ reg = [t \in Targets |-> None]
    /\ run = [r \in Runs |-> [pc |-> "unused", sha |-> None, att |-> 0, late |-> FALSE, bytes |-> 0, skip |-> FALSE]]
    /\ lock = 0
    /\ budget = MaxHuman
    /\ h = [okBad |-> FALSE, alarm |-> FALSE, early |-> FALSE, okNoWheel |-> FALSE, selfBlock |-> FALSE]
    /\ pypi = [t \in Targets |-> 0]
    /\ foreign = FALSE

Consistent == rel.ex => (rel.commit = rel.note /\ \A t \in Targets : reg[t] = rel.commit)
WheelsOf(r) == \A t \in Targets : pypi[t] = run[r].bytes
\* The commit that bytes b were built from (runs are never reused; a rebuild is b + MaxRuns).
BuildSha(b) == IF b \in 1..(2 * MaxRuns) THEN run[((b - 1) % MaxRuns) + 1].sha ELSE None

NextPc(p) == LET i == CHOOSE k \in 1..Len(Order) : Order[k] = p IN Order[i + 1]
Go(r)     == run' = [run EXCEPT ![r].pc = NextPc(run[r].pc)]
MarkLate  == [x \in Runs |-> IF run[x].pc = "create" THEN [run[x] EXCEPT !.late = TRUE] ELSE run[x]]

\* End of the publish job; frees the resource group. pyN is the registry after the step,
\* sb marks "the registry refused the run's own file" (only without SkipSame).
End(r, o, relN, regN, pyN, sb) ==
    /\ run' = [run EXCEPT ![r].pc = o]
    /\ lock' = 0
    /\ h' = [h EXCEPT
              !.okBad = @ \/ (o = "ok" /\ ~(relN.ex /\ relN.commit = run[r].sha
                                             /\ relN.note = run[r].sha
                                             /\ \A t \in Targets : regN[t] = run[r].sha)),
              !.alarm = @ \/ (o = "fail" /\ run[r].pc = "create" /\ relN.ex /\ relN.commit /= run[r].sha),
              !.early = @ \/ (run[r].pc = "create" /\ relN.ex /\ relN.commit /= run[r].sha
                                                   /\ ~run[r].late),
              !.okNoWheel = @ \/ (o = "ok" /\ ~(\A t \in Targets : BuildSha(pyN[t]) = run[r].sha)),
              !.selfBlock = @ \/ sb]

-----------------------------------------------------------------------------
(* publish.sh, one step per API call. resource_group: one job at a time.  *)

Acquire(r) ==
    /\ run[r].pc = "wait" /\ lock = 0
    /\ lock' = r /\ run' = [run EXCEPT ![r].pc = "chk", ![r].late = FALSE, ![r].skip = FALSE]
    /\ UNCHANGED <<tag, rel, reg, budget, h, pypi, foreign>>

Chk(r) ==
    /\ run[r].pc \in {"chk", "chk2"}
    /\ IF tag = run[r].sha THEN Go(r) /\ UNCHANGED <<lock, h>> ELSE End(r, "fail", rel, reg, pypi, FALSE)
    /\ UNCHANGED <<tag, rel, reg, budget, pypi, foreign>>

\* The green rule of step 3 and of the re-read after a 409.
Mine(r) == rel.ex /\ rel.commit = run[r].sha /\ rel.note = run[r].sha
             /\ (WheelCheckAt3 => WheelsOf(r))

Read(r) ==
    /\ run[r].pc = "read"
    /\ CASE ~rel.ex  -> Go(r) /\ UNCHANGED <<lock, h>>
         [] Mine(r)  -> End(r, "ok", rel, reg, pypi, FALSE)
         [] OTHER    -> End(r, "fail", rel, reg, pypi, FALSE)
    /\ UNCHANGED <<tag, rel, reg, budget, pypi, foreign>>

Up(r) ==
    /\ run[r].pc \in UpSteps
    /\ LET t == CHOOSE x \in Targets : UpS(x) = run[r].pc
           s == run[r].sha
           put == reg' = [reg EXCEPT ![t] = s]
       IN \/ End(r, "fail", rel, reg, pypi, FALSE) /\ UNCHANGED reg
          \/ IF GetBeforePut /\ reg[t] = s THEN Go(r) /\ UNCHANGED <<reg, lock, h>>
             ELSE IF GetBeforePut /\ reg[t] /= None THEN End(r, "fail", rel, reg, pypi, FALSE) /\ UNCHANGED reg
             ELSE IF DupAllowed \/ reg[t] = None THEN Go(r) /\ put /\ UNCHANGED <<lock, h>>
             ELSE End(r, "fail", rel, reg, pypi, FALSE) /\ UNCHANGED reg
    /\ UNCHANGED <<tag, rel, budget, pypi, foreign>>

\* Step 4b (D7.2, D7.3) for one wheel.
Wh(r) ==
    /\ run[r].pc \in WhSteps
    /\ LET t    == CHOOSE x \in Targets : WhS(x) = run[r].pc
           b    == run[r].bytes
           have == pypi[t]
           pyN  == [pypi EXCEPT ![t] = b]
       IN \/ End(r, "fail", rel, reg, pypi, FALSE) /\ UNCHANGED pypi   \* index 500 / transport error
          \/ /\ have = 0                                                 \* 404 or 302: absent; upload
             /\ pypi' = pyN
             /\ \/ Go(r) /\ UNCHANGED <<lock, h>>                        \* 201
                \/ End(r, "fail", rel, reg, pyN, FALSE)                  \* stored, answer lost
          \/ /\ have = b                                                 \* 200, same digest
             /\ UNCHANGED pypi
             /\ IF SkipSame THEN /\ run' = [run EXCEPT ![r].pc = NextPc(run[r].pc), ![r].skip = Probe]
                                 /\ UNCHANGED <<lock, h>>
                ELSE End(r, "fail", rel, reg, pypi, TRUE)                \* own file: 400
          \/ /\ have \notin {0, b}                                       \* 200, other digest
             /\ UNCHANGED pypi
             /\ IF DigestCmp THEN End(r, "fail", rel, reg, pypi, FALSE)
                ELSE Go(r) /\ UNCHANGED <<lock, h>>
    /\ UNCHANGED <<tag, rel, reg, budget, foreign>>

Create(r) ==
    /\ run[r].pc = "create"
    /\ CASE rel.ex ->
              run' = [run EXCEPT ![r].pc = "reread"] /\ UNCHANGED <<rel, lock, h>>
         [] tag = None -> End(r, "fail", rel, reg, pypi, FALSE) /\ UNCHANGED rel
         [] OTHER ->
              LET n == [ex |-> TRUE, commit |-> tag, note |-> run[r].sha, wb |-> run[r].bytes]
                  o == IF PostVerify /\ tag /= run[r].sha THEN "fail" ELSE "ok"
              IN rel' = n /\ End(r, o, n, reg, pypi, FALSE)
    /\ UNCHANGED <<tag, reg, budget, pypi, foreign>>

ReRead(r) ==
    /\ run[r].pc = "reread"
    /\ IF Mine(r) THEN End(r, "ok", rel, reg, pypi, FALSE) ELSE End(r, "fail", rel, reg, pypi, FALSE)
    /\ UNCHANGED <<tag, rel, reg, budget, pypi, foreign>>

-----------------------------------------------------------------------------
(* People and other jobs (budgeted).                                      *)

Use == budget > 0 /\ budget' = budget - 1
Free == {r \in Runs : run[r].pc = "unused"}

\* A tag push starts a pipeline; its builds give new wheel bytes (id = run index).
PushTag(s) ==
    /\ tag = None /\ Free /= {} /\ Use
    /\ (Retag \/ \A r \in Runs : run[r].pc = "unused")
    /\ tag' = s
    /\ LET r == CHOOSE x \in Free : \A y \in Free : x <= y
       IN run' = [MarkLate EXCEPT ![r] = [pc |-> "wait", sha |-> s, att |-> 1, late |-> FALSE, bytes |-> r, skip |-> FALSE]]
    /\ UNCHANGED <<rel, reg, lock, h, pypi, foreign>>

DeleteTag ==
    /\ Retag /\ tag /= None /\ Use
    /\ tag' = None /\ rel' = NoRel /\ run' = MarkLate
    /\ UNCHANGED <<reg, lock, h, pypi, foreign>>

DeletePackage ==
    /\ ~rel.ex /\ lock = 0 /\ \E t \in Targets : reg[t] /= None /\ Use
    /\ reg' = [t \in Targets |-> None]
    /\ UNCHANGED <<tag, rel, run, lock, h, pypi, foreign>>

DeleteRelease ==
    /\ rel.ex /\ Use
    /\ rel' = NoRel
    /\ UNCHANGED <<tag, reg, run, lock, h, pypi, foreign>>

\* As in the prior model: the person checks the generic files, not the wheels.
ManualCreate ==
    /\ Manual /\ ~rel.ex /\ tag /= None /\ \A t \in Targets : reg[t] = tag /\ Use
    /\ rel' = [ex |-> TRUE, commit |-> tag, note |-> tag, wb |-> 0]
    /\ UNCHANGED <<tag, reg, run, lock, h, pypi, foreign>>

\* GitLab can retry a failed and also a passed job. It reuses the artifacts of the pipeline.
Retry(r) ==
    /\ run[r].pc \in {"fail", "ok"} /\ run[r].att < MaxAttempt /\ Use
    /\ run' = [run EXCEPT ![r].pc = "wait", ![r].att = @ + 1]
    /\ UNCHANGED <<tag, rel, reg, lock, h, pypi, foreign>>

\* A retried build job replaces the artifacts of its pipeline with new bytes.
RebuildJob(r) ==
    /\ Rebuild /\ run[r].pc \in {"wait", "fail", "ok"} /\ run[r].bytes <= MaxRuns /\ Use
    /\ run' = [run EXCEPT ![r].bytes = @ + MaxRuns]
    /\ UNCHANGED <<tag, rel, reg, lock, h, pypi, foreign>>

\* The recovery of the D7 message: delete the version (both files of it).
DeleteVersion ==
    /\ lock = 0 /\ (DelAnyTime \/ ~rel.ex) /\ \E t \in Targets : pypi[t] /= 0 /\ Use
    /\ pypi' = [t \in Targets |-> 0]
    /\ UNCHANGED <<tag, rel, reg, run, lock, h, foreign>>

RogueUp(t, s) ==
    /\ Rogue /\ (DupAllowed \/ reg[t] = None) /\ Use
    /\ reg' = [reg EXCEPT ![t] = s]
    /\ UNCHANGED <<tag, rel, run, lock, h, pypi, foreign>>

\* Any job token of the project: the registry refuses a taken name.
RogueWheel(t) ==
    /\ RoguePypi /\ pypi[t] = 0 /\ Use
    /\ pypi' = [pypi EXCEPT ![t] = Evil]
    /\ UNCHANGED <<tag, rel, reg, run, lock, h, foreign>>

\* A file of another name: a higher version, or this version with a tag that uv prefers
\* (for example cp312-abi3-manylinux_2_39_x86_64). Step 4b never reads it.
RogueForeign ==
    /\ RoguePypi /\ ~foreign /\ Use
    /\ foreign' = TRUE
    /\ UNCHANGED <<tag, rel, reg, run, lock, h, pypi>>

Next ==
    \/ \E r \in Runs : Acquire(r) \/ Chk(r) \/ Read(r) \/ Up(r) \/ Wh(r) \/ Create(r) \/ ReRead(r)
                       \/ Retry(r) \/ RebuildJob(r)
    \/ \E s \in Shas : PushTag(s)
    \/ DeleteTag \/ DeletePackage \/ DeleteRelease \/ ManualCreate \/ DeleteVersion
    \/ \E t \in Targets, s \in Shas : RogueUp(t, s)
    \/ \E t \in Targets : RogueWheel(t)
    \/ RogueForeign

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ tag \in Shas \cup {None}
    /\ rel.ex \in BOOLEAN /\ rel.commit \in Shas \cup {None} /\ rel.note \in Shas \cup {None}
    /\ rel.wb \in Bytes
    /\ reg \in [Targets -> Shas \cup {None}]
    /\ pypi \in [Targets -> Bytes] /\ foreign \in BOOLEAN
    /\ \A r \in Runs : run[r].pc \in Steps /\ run[r].att \in 0..MaxAttempt /\ run[r].late \in BOOLEAN
                       /\ run[r].bytes \in Bytes /\ run[r].skip \in BOOLEAN
    /\ lock \in 0..MaxRuns /\ budget \in 0..MaxHuman

\* ---- prior invariants (publish-gitlab-release) ----
ReleaseConsistent == Consistent
OkMeansGood == ~h.okBad
BadIsFlagged == (rel.ex /\ ~Consistent) => h.alarm
RetagOnlyInLastGap == ~h.early
ReleaseOnTag == rel.ex => rel.commit = tag

\* ---- new invariants (step 4b) ----
\* A release that a run created: the registry holds the wheels of that run, with its digests.
WheelsOfRelease == (rel.ex /\ rel.wb /= 0) => \A t \in Targets : pypi[t] = rel.wb
\* A green publish job: at its end the registry holds, for each target, a wheel that a build
\* of its commit made (a rebuilt job after the release keeps the wheel of the release: fine).
OkMeansWheels == ~h.okNoWheel
\* A retry with the same artifacts never trips over its own upload.
NoSelfBlock == ~h.selfBlock
\* A release never sits next to a wheel that no run built (uv would install it).
NoForeignWheel == rel.ex => ~foreign

\* ---- add-windows-wheel: witnesses (expected to be violated; each trace is the evidence) ----
\* A failed job left exactly one of the NTargets wheels of its run in the registry.
NoPartialFail == ~\E r \in Runs : run[r].pc = "fail"
                                 /\ Cardinality({t \in Targets : pypi[t] = run[r].bytes}) = 1
\* A job skipped a stored wheel of its run at step 4b and ended green (needs Probe = TRUE).
NoSkipOk == ~\E r \in Runs : run[r].pc = "ok" /\ run[r].skip
=============================================================================
