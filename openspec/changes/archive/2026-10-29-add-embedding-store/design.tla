------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-embedding-store, design revision 2: the queue protocol (D7) and the *)
(* drain under a supervised child (D8).                                    *)
(*                                                                         *)
(* Files are explicit: two paths, `q` = embed.queue and                    *)
(* `d` = embed.queue.draining, name inodes. An inode number is reused only *)
(* when no path and no open descriptor names it (the kernel rule). Each    *)
(* inode has its own `flock`. `embed.lock` is one lock (`elk`).            *)
(*                                                                         *)
(* Hook append (one per created tag):                                      *)
(*   open(q, O_CREAT) -> flock (may time out) -> fstat(fd) = lstat(q)?     *)
(*   -> one write -> close.  A mismatch (ENOENT counts as a mismatch)      *)
(*   closes and opens again, at most MaxTries opens.                       *)
(* Drain (`giraph embed --queue`):                                       *)
(*   flock embed.lock (no wait) -> if d absent: open q, flock it,          *)
(*   rename(q, d), close -> read d line by line -> unlink d -> again.      *)
(* Crashes: a hook can die at any step (deadline kill); a drain can die at *)
(* any step (deadline kill, `watch --stop`) or exit non-zero on a          *)
(* transient store error. The kernel drops every lock of a dead process.   *)
(* Two drainers model the watcher drain child and a manual run, or a       *)
(* drain child and its restarted successor.                                *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
    Writers,          \* hook workers (model values)
    Drainers,         \* drain processes (model values)
    Nobody,           \* lock holder "none" (model value)
    N,                \* appends per writer
    Inodes,           \* inode numbers 1..K; 0 = no inode
    MaxHookCrash,     \* hook deaths in one behavior
    MaxDrainCrash,    \* drain deaths in one behavior
    MaxTransient,     \* transient (store down) exits in one behavior
    MaxTries,         \* hook opens per line (design: 3)
    StartAnytime,     \* TRUE: a drain can start with an empty queue (manual run)
    PoisonOn, PW,     \* line <<PW, 1>> fails on every try (input-dependent error)
    PoisonSkipAfter,  \* 0: design (always transient); k > 0: skip after k failures
    PoisonPermanent,  \* TRUE: revision 3 classifier: a permanent error skips the line at once
    \* Mutants. All FALSE is the design.
    NoInodeCheck,     \* hook writes without the fstat/lstat check
    EnoentPasses,     \* hook treats lstat ENOENT as "same file"
    RenameNoFlock,    \* drain renames q without the flock of q
    DeleteEarly,      \* drain unlinks d before all its lines are done
    SealOverDraining, \* drain seals q while d exists (rename over d)
    QueueFirst,       \* drain processes q in place while d exists
    NoEmbedLock       \* drain does not take embed.lock

Lines  == Writers \X (1..N)
Poison == IF PoisonOn THEN {<<PW, 1>>} ELSE {}
Min(S) == CHOOSE i \in S : \A j \in S : i <= j

VARIABLES
    path,       \* [q |-> inode or 0, d |-> inode or 0]
    content,    \* [Inodes -> Seq(Lines)]
    flk,        \* [Inodes -> Writers \cup Drainers \cup {Nobody}]: flock of a queue inode
    elk,        \* holder of embed.lock
    sealed,     \* [Inodes -> BOOLEAN]: renamed to d since its allocation
    hpc, hfd, hk, htries,                   \* hook: step, fd inode, line index, opens
    dpc, dfd, rfd, rpos, dgone, inplace,    \* drain: step, q fd, read fd, cursor, flags
    success,    \* lines whose write returned success
    wseq,       \* successful writes in order
    done,       \* lines whose embed step finished (or that were skipped as permanent)
    eseq,       \* lines in the order of their first embed step
    late,       \* lines written into an inode after it was sealed
    hcrash, dcrash, transient, pfail

hvars == <<hpc, hfd, hk, htries>>
dvars == <<dpc, dfd, rfd, rpos, dgone, inplace>>
ovars == <<success, wseq, done, eseq, late>>
cvars == <<hcrash, dcrash, transient, pfail>>
fvars == <<path, content, flk, elk, sealed>>
vars  == <<fvars, hvars, dvars, ovars, cvars>>

InUse == ({path.q, path.d}
          \cup {hfd[w] : w \in Writers}
          \cup {dfd[x] : x \in Drainers}
          \cup {rfd[x] : x \in Drainers}) \ {0}

InFile(i, l) == i # 0 /\ \E k \in 1..Len(content[i]) : content[i][k] = l

Pending == \/ path.q # 0 /\ content[path.q] # <<>>
           \/ path.d # 0 /\ content[path.d] # <<>>

Init ==
    /\ path = [q |-> 0, d |-> 0]
    /\ content = [i \in Inodes |-> <<>>]
    /\ flk = [i \in Inodes |-> Nobody]
    /\ elk = Nobody
    /\ sealed = [i \in Inodes |-> FALSE]
    /\ hpc = [w \in Writers |-> "open"]
    /\ hfd = [w \in Writers |-> 0]
    /\ hk = [w \in Writers |-> 1]
    /\ htries = [w \in Writers |-> 0]
    /\ dpc = [x \in Drainers |-> "idle"]
    /\ dfd = [x \in Drainers |-> 0]
    /\ rfd = [x \in Drainers |-> 0]
    /\ rpos = [x \in Drainers |-> 0]
    /\ dgone = [x \in Drainers |-> FALSE]
    /\ inplace = [x \in Drainers |-> FALSE]
    /\ success = {} /\ wseq = <<>> /\ done = {} /\ eseq = <<>> /\ late = {}
    /\ hcrash = 0 /\ dcrash = 0 /\ transient = 0 /\ pfail = 0

-----------------------------------------------------------------------------
(* Hook worker *)

Cur(w) == <<w, hk[w]>>

\* The hook leaves the current line (written, given up, or dead) and moves on.
NextLine(w) ==
    /\ hk' = [hk EXCEPT ![w] = @ + 1]
    /\ hpc' = [hpc EXCEPT ![w] = IF hk[w] < N THEN "open" ELSE "done"]
    /\ htries' = [htries EXCEPT ![w] = 0]
    /\ hfd' = [hfd EXCEPT ![w] = 0]

Unlock(p, i) == IF i # 0 /\ flk[i] = p THEN [flk EXCEPT ![i] = Nobody] ELSE flk

\* open(q, O_WRONLY|O_APPEND|O_CREAT|O_NOFOLLOW): atomic open-or-create.
HOpen(w) ==
    /\ hpc[w] = "open"
    /\ IF path.q = 0
       THEN /\ Inodes \ InUse # {}
            /\ LET i == Min(Inodes \ InUse) IN
               /\ path' = [path EXCEPT !.q = i]
               /\ content' = [content EXCEPT ![i] = <<>>]
               /\ sealed' = [sealed EXCEPT ![i] = FALSE]
               /\ hfd' = [hfd EXCEPT ![w] = i]
       ELSE /\ hfd' = [hfd EXCEPT ![w] = path.q]
            /\ UNCHANGED <<path, content, sealed>>
    /\ hpc' = [hpc EXCEPT ![w] = "lock"]
    /\ UNCHANGED <<flk, elk, hk, htries, dvars, ovars, cvars>>

HLock(w) ==
    /\ hpc[w] = "lock"
    /\ flk[hfd[w]] = Nobody
    /\ flk' = [flk EXCEPT ![hfd[w]] = w]
    /\ hpc' = [hpc EXCEPT ![w] = "check"]
    /\ UNCHANGED <<path, content, elk, sealed, hfd, hk, htries, dvars, ovars, cvars>>

\* The 1-second wait ends: log, give up the line.
HTimeout(w) ==
    /\ hpc[w] = "lock"
    /\ flk[hfd[w]] \notin {Nobody, w}
    /\ NextLine(w)
    /\ UNCHANGED <<fvars, dvars, ovars, cvars>>

HCheck(w) ==
    /\ hpc[w] = "check"
    /\ LET same == IF path.q = 0 THEN EnoentPasses ELSE path.q = hfd[w] IN
       IF NoInodeCheck \/ same
       THEN /\ hpc' = [hpc EXCEPT ![w] = "write"]
            /\ UNCHANGED <<flk, hfd, hk, htries>>
       ELSE /\ flk' = Unlock(w, hfd[w])
            /\ IF htries[w] + 1 < MaxTries
               THEN /\ htries' = [htries EXCEPT ![w] = @ + 1]
                    /\ hfd' = [hfd EXCEPT ![w] = 0]
                    /\ hpc' = [hpc EXCEPT ![w] = "open"]
                    /\ UNCHANGED hk
               ELSE NextLine(w)
    /\ UNCHANGED <<path, content, elk, sealed, dvars, ovars, cvars>>

\* One write(2) call; it returns success.
HWrite(w) ==
    /\ hpc[w] = "write"
    /\ LET i == hfd[w]
           l == Cur(w) IN
       /\ content' = [content EXCEPT ![i] = Append(@, l)]
       /\ success' = success \cup {l}
       /\ wseq' = Append(wseq, l)
       /\ late' = IF sealed[i] THEN late \cup {l} ELSE late
    /\ hpc' = [hpc EXCEPT ![w] = "close"]
    /\ UNCHANGED <<path, flk, elk, sealed, hfd, hk, htries, dvars, done, eseq, cvars>>

HClose(w) ==
    /\ hpc[w] = "close"
    /\ flk' = Unlock(w, hfd[w])
    /\ NextLine(w)
    /\ UNCHANGED <<path, content, elk, sealed, dvars, ovars, cvars>>

\* Deadline kill at any step: the kernel drops the flock and the fd.
HCrash(w) ==
    /\ hcrash < MaxHookCrash
    /\ hpc[w] \in {"lock", "check", "write", "close"}
    /\ hcrash' = hcrash + 1
    /\ flk' = Unlock(w, hfd[w])
    /\ NextLine(w)
    /\ UNCHANGED <<path, content, elk, sealed, dvars, ovars, dcrash, transient, pfail>>

-----------------------------------------------------------------------------
(* Drain *)

\* Process exit (status 0, non-zero, or death): the kernel drops every lock.
Exit(x) ==
    /\ dpc' = [dpc EXCEPT ![x] = "idle"]
    /\ elk' = IF elk = x THEN Nobody ELSE elk
    /\ flk' = [i \in Inodes |-> IF flk[i] = x THEN Nobody ELSE flk[i]]
    /\ dfd' = [dfd EXCEPT ![x] = 0]
    /\ rfd' = [rfd EXCEPT ![x] = 0]
    /\ rpos' = [rpos EXCEPT ![x] = 0]
    /\ dgone' = [dgone EXCEPT ![x] = FALSE]
    /\ inplace' = [inplace EXCEPT ![x] = FALSE]

\* D8 step 1-2: start a child when a queue file holds a byte (or by hand).
\* D7 step 1: flock(embed.lock, LOCK_NB); a held lock means exit 0 (a stutter).
DStart(x) ==
    /\ dpc[x] = "idle"
    /\ StartAnytime \/ Pending
    /\ IF NoEmbedLock THEN UNCHANGED elk ELSE elk = Nobody /\ elk' = x
    /\ dpc' = [dpc EXCEPT ![x] = "sealchk"]
    /\ UNCHANGED <<path, content, flk, sealed, hvars, dfd, rfd, rpos, dgone, inplace, ovars, cvars>>

\* D7 step 2.
DSealCheck(x) ==
    /\ dpc[x] = "sealchk"
    /\ IF QueueFirst /\ path.q # 0 /\ path.d # 0 /\ ~inplace[x]
       THEN \* mutant: read q in place before d
            /\ rfd' = [rfd EXCEPT ![x] = path.q]
            /\ rpos' = [rpos EXCEPT ![x] = 0]
            /\ inplace' = [inplace EXCEPT ![x] = TRUE]
            /\ dpc' = [dpc EXCEPT ![x] = "read"]
            /\ UNCHANGED <<flk, elk, dfd, dgone>>
       ELSE IF path.d # 0 /\ ~(SealOverDraining /\ path.q # 0)
       THEN /\ rfd' = [rfd EXCEPT ![x] = path.d]
            /\ rpos' = [rpos EXCEPT ![x] = 0]
            /\ dpc' = [dpc EXCEPT ![x] = "read"]
            /\ UNCHANGED <<flk, elk, dfd, dgone, inplace>>
       ELSE IF path.q # 0
       THEN /\ dfd' = [dfd EXCEPT ![x] = path.q]   \* open(q, O_RDONLY|O_NOFOLLOW)
            /\ dpc' = [dpc EXCEPT ![x] = IF RenameNoFlock THEN "sealren" ELSE "seallock"]
            /\ UNCHANGED <<flk, elk, rfd, rpos, dgone, inplace>>
       ELSE Exit(x)                                \* both absent: exit 0
    /\ UNCHANGED <<path, content, sealed, hvars, ovars, cvars>>

DSealLock(x) ==
    /\ dpc[x] = "seallock"
    /\ flk[dfd[x]] = Nobody
    /\ flk' = [flk EXCEPT ![dfd[x]] = x]
    /\ dpc' = [dpc EXCEPT ![x] = "sealren"]
    /\ UNCHANGED <<path, content, elk, sealed, hvars, dfd, rfd, rpos, dgone, inplace, ovars, cvars>>

\* rename("embed.queue", "embed.queue.draining"): by path; it replaces d.
DSealRename(x) ==
    /\ dpc[x] = "sealren"
    /\ IF path.q = 0
       THEN UNCHANGED <<path, sealed>>                    \* ENOENT
       ELSE /\ path' = [q |-> 0, d |-> path.q]
            /\ sealed' = [sealed EXCEPT ![path.q] = TRUE]
    /\ dpc' = [dpc EXCEPT ![x] = "sealclose"]
    /\ UNCHANGED <<content, flk, elk, hvars, dfd, rfd, rpos, dgone, inplace, ovars, cvars>>

DSealClose(x) ==
    /\ dpc[x] = "sealclose"
    /\ flk' = Unlock(x, dfd[x])
    /\ dfd' = [dfd EXCEPT ![x] = 0]
    /\ dpc' = [dpc EXCEPT ![x] = "sealchk"]
    /\ UNCHANGED <<path, content, elk, sealed, hvars, rfd, rpos, dgone, inplace, ovars, cvars>>

Line(x) == content[rfd[x]][rpos[x] + 1]
HasLine(x) == dpc[x] = "read" /\ rpos[x] < Len(content[rfd[x]])
Skips == PoisonPermanent \/ (PoisonSkipAfter > 0 /\ pfail >= PoisonSkipAfter)

\* D7 step 3: the embed step of one line (or a permanent skip).
DProcess(x) ==
    /\ HasLine(x)
    /\ Line(x) \notin Poison \/ Skips
    /\ done' = done \cup {Line(x)}
    /\ eseq' = IF Line(x) \in done THEN eseq ELSE Append(eseq, Line(x))
    /\ rpos' = [rpos EXCEPT ![x] = @ + 1]
    /\ UNCHANGED <<fvars, hvars, dpc, dfd, rfd, dgone, inplace, success, wseq, late, cvars>>

\* A store or model error on this input: exit non-zero, keep d (design: transient).
DPoisonFail(x) ==
    /\ HasLine(x)
    /\ Line(x) \in Poison
    /\ ~Skips
    /\ pfail' = IF pfail < PoisonSkipAfter THEN pfail + 1 ELSE pfail
    /\ Exit(x)
    /\ UNCHANGED <<path, content, sealed, hvars, ovars, hcrash, dcrash, transient>>

\* Store down: exit non-zero, keep d.
DFail(x) ==
    /\ HasLine(x)
    /\ transient < MaxTransient
    /\ transient' = transient + 1
    /\ Exit(x)
    /\ UNCHANGED <<path, content, sealed, hvars, ovars, hcrash, dcrash, pfail>>

DEof(x) ==
    /\ dpc[x] = "read"
    /\ rpos[x] = Len(content[rfd[x]])
    /\ IF inplace[x] \/ dgone[x]
       THEN /\ rfd' = [rfd EXCEPT ![x] = 0]
            /\ rpos' = [rpos EXCEPT ![x] = 0]
            /\ dgone' = [dgone EXCEPT ![x] = FALSE]
            /\ dpc' = [dpc EXCEPT ![x] = "sealchk"]
       ELSE /\ dpc' = [dpc EXCEPT ![x] = "delete"]
            /\ UNCHANGED <<rfd, rpos, dgone>>
    /\ UNCHANGED <<fvars, hvars, dfd, inplace, ovars, cvars>>

\* D7 step 4: unlink("embed.queue.draining"), by path.
DDelete(x) ==
    /\ dpc[x] = "delete"
    /\ path' = [path EXCEPT !.d = 0]
    /\ rfd' = [rfd EXCEPT ![x] = 0]
    /\ rpos' = [rpos EXCEPT ![x] = 0]
    /\ dpc' = [dpc EXCEPT ![x] = "sealchk"]
    /\ UNCHANGED <<content, flk, elk, sealed, hvars, dfd, dgone, inplace, ovars, cvars>>

\* Mutant: unlink d first, then embed the lines from the open fd.
DDeleteEarly(x) ==
    /\ DeleteEarly
    /\ dpc[x] = "read" /\ ~dgone[x] /\ ~inplace[x]
    /\ path' = [path EXCEPT !.d = 0]
    /\ dgone' = [dgone EXCEPT ![x] = TRUE]
    /\ UNCHANGED <<content, flk, elk, sealed, hvars, dpc, dfd, rfd, rpos, inplace, ovars, cvars>>

\* Deadline kill, `watch --stop`, or any death at any step.
DCrash(x) ==
    /\ dcrash < MaxDrainCrash
    /\ dpc[x] # "idle"
    /\ dcrash' = dcrash + 1
    /\ Exit(x)
    /\ UNCHANGED <<path, content, sealed, hvars, ovars, hcrash, transient, pfail>>

-----------------------------------------------------------------------------

HStep(w) == HOpen(w) \/ HLock(w) \/ HCheck(w) \/ HWrite(w) \/ HClose(w)
DStep(x) == \/ DStart(x) \/ DSealCheck(x) \/ DSealLock(x) \/ DSealRename(x)
            \/ DSealClose(x) \/ DProcess(x) \/ DPoisonFail(x) \/ DEof(x)
            \/ DDelete(x) \/ DDeleteEarly(x)

Next ==
    \/ \E w \in Writers : HStep(w) \/ HTimeout(w) \/ HCrash(w)
    \/ \E x \in Drainers : DStep(x) \/ DFail(x) \/ DCrash(x)

Spec == Init /\ [][Next]_vars
FairSpec == Spec /\ \A w \in Writers : WF_vars(HStep(w))
                 /\ \A x \in Drainers : WF_vars(DStep(x))

-----------------------------------------------------------------------------
(* Properties *)

TypeOK ==
    /\ path.q \in Inodes \cup {0} /\ path.d \in Inodes \cup {0}
    /\ elk \in Drainers \cup {Nobody}
    /\ \A i \in Inodes : flk[i] \in Writers \cup Drainers \cup {Nobody}
    /\ success \subseteq Lines /\ done \subseteq Lines /\ late \subseteq Lines

\* Every line whose write returned success is embedded, or it is in a file
\* that a path names (so a later drain reads it).
NoLostLine ==
    \A l \in success : l \in done \/ InFile(path.q, l) \/ InFile(path.d, l)

\* No hook writes into an inode after the drain sealed (renamed) it.
NoWriteAfterSeal == late = {}

AtMostOneDrainer == Cardinality({x \in Drainers : dpc[x] # "idle"}) <= 1

DrainerHoldsLock == \A x \in Drainers : dpc[x] # "idle" => elk = x

Idx(s, e) == CHOOSE k \in 1..Len(s) : s[k] = e

\* Lines are embedded (first time) in the order in which their writes returned.
FIFO == \A i, j \in 1..Len(eseq) : i < j => Idx(wseq, eseq[i]) < Idx(wseq, eseq[j])

\* Liveness, with fairness and the store up after MaxTransient failures.
AllEmbedded == \A l \in Lines : (l \in success) ~> (l \in done)
\* Lines other than a poison line are embedded.
OthersEmbedded == \A l \in Lines \ Poison : (l \in success) ~> (l \in done)

Symm == Permutations(Writers) \cup Permutations(Drainers)

\* Reachability probes (probes.cfg): each must FAIL, which shows that the
\* model reaches the state (no vacuous pass).
ProbeAllDone    == done # Lines                                  \* every line embedded
ProbeReopen     == \A w \in Writers : htries[w] = 0              \* inode check failed, hook reopened
ProbeLockSealed == ~\E w \in Writers : hpc[w] = "check" /\ sealed[hfd[w]]  \* hook holds the flock of a sealed inode
ProbeResume     == ~(dcrash > 0 /\ \E x \in Drainers : dpc[x] = "read" /\ rfd[x] # 0
                       /\ \E l \in done : InFile(rfd[x], l))     \* restart re-reads a half-done d
ProbeTwoFiles   == ~(path.q # 0 /\ path.d # 0 /\ content[path.q] # <<>> /\ content[path.d] # <<>>)
=============================================================================
