------------------------------ MODULE design ------------------------------
(* publish-gitlab-release: publish.sh against GitLab releases + generic    *)
(* package registry, with a person and other job tokens acting between     *)
(* the calls. Facts from GitLab (master source / 19.x docs):               *)
(*  - Releases::CreateService: existing tag is used, ref ignored; release  *)
(*    sha := tag.dereferenced_target at create time; 409 if one exists;    *)
(*    422 'Ref is not specified' when the tag is missing and no ref.        *)
(*  - "Deleting a Git tag associated with a release also deletes the       *)
(*    release."                                                            *)
(*  - Generic upload: duplicates allowed by default; download returns the  *)
(*    last file of that name; with duplicates off a re-upload is 400.      *)
(*  - Every job of the project has a CI_JOB_TOKEN with the same rights.    *)
EXTENDS Naturals, FiniteSets, Sequences, TLC

CONSTANTS Shas, MaxRuns, MaxAttempt, MaxHuman,
          PostVerify,    \* fix: compare commit.id of the create response with the run commit
          DupAllowed,    \* generic duplicates allowed (GitLab default TRUE)
          GetBeforePut,  \* fix: GET each file first; skip if same content, fail if other
          Rogue,         \* another job token of the project PUTs a file
          Retag          \* a maintainer deletes the protected tag in the UI and pushes it again

None    == "none"
Targets == {"lin", "mac"}
Runs    == 1..MaxRuns
NoRel   == [ex |-> FALSE, commit |-> None, note |-> None]
Steps   == {"unused", "wait", "chk", "read", "up1", "up2", "create", "ok", "fail"}
Order   == <<"chk", "read", "up1", "up2", "create">>   \* D3 + D4 + D5: read before any write

VARIABLES tag, rel, reg, run, lock, budget, h
vars == <<tag, rel, reg, run, lock, budget, h>>

Init ==
    /\ tag = None
    /\ rel = NoRel
    /\ reg = [t \in Targets |-> None]
    /\ run = [r \in Runs |-> [pc |-> "unused", sha |-> None, att |-> 0]]
    /\ lock = 0
    /\ budget = MaxHuman
    /\ h = [okBad |-> FALSE, alarm |-> FALSE]

Consistent == rel.ex => (rel.commit = rel.note /\ \A t \in Targets : reg[t] = rel.commit)

NextPc(p) == LET i == CHOOSE k \in 1..Len(Order) : Order[k] = p IN Order[i + 1]
Go(r)     == run' = [run EXCEPT ![r].pc = NextPc(run[r].pc)]

\* End of the publish job; frees the resource group.
End(r, o, relN, regN) ==
    /\ run' = [run EXCEPT ![r].pc = o]
    /\ lock' = 0
    /\ h' = [h EXCEPT
              !.okBad = @ \/ (o = "ok" /\ ~(relN.ex /\ relN.commit = run[r].sha
                                             /\ relN.note = run[r].sha
                                             /\ \A t \in Targets : regN[t] = run[r].sha)),
              !.alarm = @ \/ (o = "fail" /\ run[r].pc = "create" /\ relN.ex /\ relN.commit /= run[r].sha)]

-----------------------------------------------------------------------------
(* publish.sh, one step per API call. resource_group: one job at a time.  *)

Acquire(r) ==
    /\ run[r].pc = "wait" /\ lock = 0
    /\ lock' = r /\ run' = [run EXCEPT ![r].pc = "chk"]
    /\ UNCHANGED <<tag, rel, reg, budget, h>>

\* D4: GET repository/tags/:tag, commit.id = CI_COMMIT_SHA.
Chk(r) ==
    /\ run[r].pc = "chk"
    /\ IF tag = run[r].sha THEN Go(r) /\ UNCHANGED <<lock, h>> ELSE End(r, "fail", rel, reg)
    /\ UNCHANGED <<tag, rel, reg, budget>>

\* D5: GET releases/:tag.
Read(r) ==
    /\ run[r].pc = "read"
    /\ CASE ~rel.ex -> Go(r) /\ UNCHANGED <<lock, h>>
         [] rel.commit = run[r].sha /\ rel.note = run[r].sha -> End(r, "ok", rel, reg)
         [] OTHER -> End(r, "fail", rel, reg)
    /\ UNCHANGED <<tag, rel, reg, budget>>

\* D3: PUT one file. It can also fail on the network (re-run case).
Up(r) ==
    /\ run[r].pc \in {"up1", "up2"}
    /\ LET t == IF run[r].pc = "up1" THEN "lin" ELSE "mac"
           s == run[r].sha
           put == reg' = [reg EXCEPT ![t] = s]
       IN \/ End(r, "fail", rel, reg) /\ UNCHANGED reg
          \/ IF GetBeforePut /\ reg[t] = s THEN Go(r) /\ UNCHANGED <<reg, lock, h>>
             ELSE IF GetBeforePut /\ reg[t] /= None THEN End(r, "fail", rel, reg) /\ UNCHANGED reg
             ELSE IF DupAllowed \/ reg[t] = None THEN Go(r) /\ put /\ UNCHANGED <<lock, h>>
             ELSE End(r, "fail", rel, reg) /\ UNCHANGED reg      \* 400 duplicate
    /\ UNCHANGED <<tag, rel, budget>>

\* D5/D7: POST releases with tag_name, no ref, links inside. GitLab takes the
\* commit from the tag as it is NOW.
Create(r) ==
    /\ run[r].pc = "create"
    /\ IF rel.ex \/ tag = None
       THEN End(r, "fail", rel, reg) /\ UNCHANGED rel          \* 409 / 422
       ELSE LET n == [ex |-> TRUE, commit |-> tag, note |-> run[r].sha]
                o == IF PostVerify /\ tag /= run[r].sha THEN "fail" ELSE "ok"
            IN rel' = n /\ End(r, o, n, reg)
    /\ UNCHANGED <<tag, reg, budget>>

-----------------------------------------------------------------------------
(* People and other jobs (budgeted).                                      *)

Use == budget > 0 /\ budget' = budget - 1
Free == {r \in Runs : run[r].pc = "unused"}

\* A maintainer pushes the protected tag; the push starts a pipeline whose
\* gate and builds are abstracted: its publish job becomes pending.
PushTag(s) ==
    /\ tag = None /\ Free /= {} /\ Use
    /\ (tag /= None \/ Retag \/ \A r \in Runs : run[r].pc = "unused")
    /\ tag' = s
    /\ LET r == CHOOSE x \in Free : \A y \in Free : x <= y
       IN run' = [run EXCEPT ![r] = [pc |-> "wait", sha |-> s, att |-> 1]]
    /\ UNCHANGED <<rel, reg, lock, h>>

\* Delete in the UI. GitLab deletes the release of the tag too.
DeleteTag ==
    /\ Retag /\ tag /= None /\ Use
    /\ tag' = None /\ rel' = NoRel
    /\ UNCHANGED <<reg, run, lock, h>>

\* Documented recovery: delete the package files while no release exists
\* and no publish job runs.
DeletePackage ==
    /\ ~rel.ex /\ lock = 0 /\ \E t \in Targets : reg[t] /= None /\ Use
    /\ reg' = [t \in Targets |-> None]
    /\ UNCHANGED <<tag, rel, run, lock, h>>

\* A person deletes the release in the UI (the tag stays).
DeleteRelease ==
    /\ rel.ex /\ Use
    /\ rel' = NoRel
    /\ UNCHANGED <<tag, reg, run, lock, h>>

Retry(r) ==
    /\ run[r].pc = "fail" /\ run[r].att < MaxAttempt /\ Use
    /\ run' = [run EXCEPT ![r].pc = "wait", ![r].att = @ + 1]
    /\ UNCHANGED <<tag, rel, reg, lock, h>>

\* Any other job (gate, build, a later dry run) uses its own CI_JOB_TOKEN.
RogueUp(t, s) ==
    /\ Rogue /\ (DupAllowed \/ reg[t] = None) /\ Use
    /\ reg' = [reg EXCEPT ![t] = s]
    /\ UNCHANGED <<tag, rel, run, lock, h>>

Next ==
    \/ \E r \in Runs : Acquire(r) \/ Chk(r) \/ Read(r) \/ Up(r) \/ Create(r) \/ Retry(r)
    \/ \E s \in Shas : PushTag(s)
    \/ DeleteTag \/ DeletePackage \/ DeleteRelease
    \/ \E t \in Targets, s \in Shas : RogueUp(t, s)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ tag \in Shas \cup {None}
    /\ rel.ex \in BOOLEAN /\ rel.commit \in Shas \cup {None} /\ rel.note \in Shas \cup {None}
    /\ reg \in [Targets -> Shas \cup {None}]
    /\ \A r \in Runs : run[r].pc \in Steps /\ run[r].att \in 0..MaxAttempt
    /\ lock \in 0..MaxRuns /\ budget \in 0..MaxHuman

\* A release names one commit (GitLab commit = first line of the notes) and
\* its links serve the files built from that commit.
ReleaseConsistent == Consistent
\* A green publish job means a release for its commit with its files.
OkMeansGood == ~h.okBad
\* A bad release never stays silent: some publish job failed on it.
BadIsFlagged == (rel.ex /\ ~Consistent) => h.alarm
\* Sanity: the release commit is the tag commit (GitLab deletes it with the tag).
ReleaseOnTag == rel.ex => rel.commit = tag
=============================================================================
