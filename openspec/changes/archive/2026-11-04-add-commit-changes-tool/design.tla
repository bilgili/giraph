------------------------------- MODULE design -------------------------------
(* add-commit-changes-tool, design review model.

   Part H: which fold is the "pre" side of commit_changes while tags appear
   in any order: the hook, a hook that failed or was skipped (rebase, the
   supervise deadline) and a later backfill, and `init`, which writes a
   root delta at HEAD before backfill tags the older commits.
     Rule = "graphParent": design D2 (git parent of the tag target; an
                           alias tag returns no change).
     Rule = "source":      review fix (nearest tagged first-parent ancestor
                           of the source commit now, the hook base rule).

   Part C: the server FoldCache under one mutex, shared by commit_changes
   and the slot reset (advance::fold_of), with the tool deadline and client
   retries. A blocking task runs on after its deadline.
     Keep = "c": design D7 (keep_only(c) after the compare).
     Keep = "p": review fix (keep_only(p) after the fold of p and after
                 the compare).
     SplitLock:  the lock is released between the fold of p and of c. *)
EXTENDS Integers, FiniteSets

CONSTANTS Rule, Keep, SplitLock, MaxResets

None == -1

(* ---------------------------- Part H ----------------------------------- *)
Src == 0..3
(* Graph content of each source commit (first-parent line 0-1-2-3):
   1 adds y, 2 changes no graph content (alias), 3 removes y (a revert). *)
G == [i \in Src |-> IF i \in {1, 2} THEN {"x", "y"} ELSE {"x"}]

VARIABLES tag,   \* tag[i]: graph commit of refs/tags/src/<i>; a graph commit id is its subject src
          gpar   \* gpar[g]: git parent of graph commit g

Max(S) == CHOOSE m \in S : \A j \in S : j <= m
Tagged(i) == tag[i] # None
Bases(i) == {j \in Src : j < i /\ Tagged(j)}

(* sync::ensure_tag. *)
TagIt(i) ==
  /\ ~Tagged(i)
  /\ IF Bases(i) = {}
       THEN /\ tag' = [tag EXCEPT ![i] = i]                 \* root delta
            /\ gpar' = [gpar EXCEPT ![i] = None]
       ELSE LET gb == tag[Max(Bases(i))] IN
            IF G[i] = G[gb]
              THEN /\ tag' = [tag EXCEPT ![i] = gb]          \* empty-delta alias
                   /\ UNCHANGED gpar
              ELSE /\ tag' = [tag EXCEPT ![i] = i]
                   /\ gpar' = [gpar EXCEPT ![i] = gb]

Diff(a, b) == <<b \ a, a \ b>>   \* <<added, removed>>

Pre(i) ==
  IF Rule = "graphParent"
    THEN IF tag[i] # i THEN G[tag[i]]                      \* alias: no change
         ELSE IF gpar[i] = None THEN {} ELSE G[gpar[i]]
    ELSE IF Bases(i) = {} THEN {} ELSE G[tag[Max(Bases(i))]]

Base(i) ==
  IF Rule = "graphParent"
    THEN IF gpar[i] = None THEN None ELSE gpar[i]          \* graph_commit_source(p)
    ELSE IF Bases(i) = {} THEN None ELSE Max(Bases(i))

Result(i) == Diff(Pre(i), G[tag[i]])

(* A commit whose first parent has a tag gets exactly its own change. *)
HistoryCorrect ==
  \A i \in Src \ {0} : (Tagged(i) /\ Tagged(i - 1)) => Result(i) = Diff(G[i - 1], G[i])

(* A real delta of such a commit names that parent as base. *)
BaseCorrect ==
  \A i \in Src \ {0} : (Tagged(i) /\ Tagged(i - 1) /\ tag[i] = i) => Base(i) = i - 1

ContentOK == \A i \in Src : Tagged(i) => G[tag[i]] = G[i]

(* ---------------------------- Part C ----------------------------------- *)
W == {1, 2}       \* blocking tasks of commit_changes
ADV == 3          \* lock holder: the slot reset
(* One first-parent graph chain: P (pre) <- C (post) <- H (the view). *)
Anc == [x \in {"P", "C", "H"} |->
          CASE x = "P" -> {} [] x = "C" -> {"P"} [] x = "H" -> {"P", "C"}]

VARIABLES cache,  \* graph commits with a fold in the FoldCache
          lock,   \* 0 free, a worker, or ADV
          ws,     \* worker step
          cur,    \* worker of the client's live attempt, 0 none
          cl,     \* "ask" until the client has an answer, then "ok"
          adv,    \* slot reset step
          resets  \* slot resets so far

Cheap(x) == x \in cache \/ Anc[x] \cap cache # {}

(* A fold that is not cheap outlasts the tool deadline: the live attempt
   times out (the client may ask again); the blocking task runs on. *)
Expire(x) == cur' = IF Cheap(x) THEN cur ELSE 0

Issue ==
  /\ cl = "ask" /\ cur = 0
  /\ \E w \in W : ws[w] = "free" /\ ws' = [ws EXCEPT ![w] = "wait"] /\ cur' = w
  /\ UNCHANGED <<cache, lock, cl, adv, resets>>

Acquire(w) ==
  /\ ws[w] \in {"wait", "waitC"} /\ lock = 0
  /\ lock' = w
  /\ ws' = [ws EXCEPT ![w] = IF ws[w] = "wait" THEN "foldP" ELSE "foldC"]
  /\ UNCHANGED <<cache, cur, cl, adv, resets>>

FoldP(w) ==
  /\ ws[w] = "foldP"
  /\ cache' = IF Keep = "p" THEN {"P"} ELSE cache \cup {"P"}
  /\ Expire("P")
  /\ ws' = [ws EXCEPT ![w] = IF SplitLock THEN "waitC" ELSE "foldC"]
  /\ lock' = IF SplitLock THEN 0 ELSE lock
  /\ UNCHANGED <<cl, adv, resets>>

FoldC(w) ==
  /\ ws[w] = "foldC"
  /\ cache' = cache \cup {"C"}
  /\ Expire("C")
  /\ ws' = [ws EXCEPT ![w] = "cmp"]
  /\ UNCHANGED <<lock, cl, adv, resets>>

Compare(w) ==
  /\ ws[w] = "cmp"
  /\ cache' = {IF Keep = "p" THEN "P" ELSE "C"}
  /\ lock' = 0
  /\ ws' = [ws EXCEPT ![w] = "free"]
  /\ cl' = IF cur = w THEN "ok" ELSE cl
  /\ cur' = IF cur = w THEN 0 ELSE cur
  /\ UNCHANGED <<adv, resets>>

AdvLock ==
  /\ adv = "idle" /\ resets < MaxResets /\ lock = 0
  /\ lock' = ADV /\ adv' = "fold"
  /\ UNCHANGED <<cache, ws, cur, cl, resets>>

AdvFold ==   \* fold_of(h): fold, then keep_only(h)
  /\ adv = "fold"
  /\ cache' = {"H"}
  /\ Expire("H")
  /\ lock' = 0 /\ adv' = "idle" /\ resets' = resets + 1
  /\ UNCHANGED <<ws, cl>>

(* At the compare both folds are in the cache (two `get` borrows). *)
SafeCompare == \A w \in W : ws[w] = "cmp" => {"P", "C"} \subseteq cache

(* At most two folds in the cache (design D7 peak). *)
MemBound == Cardinality(cache) <= 2

Answered == <>(cl = "ok")

(* ---------------------------- Spec ------------------------------------- *)
hvars == <<tag, gpar>>
cvars == <<cache, lock, ws, cur, cl, adv, resets>>
vars == <<hvars, cvars>>

Init ==
  /\ tag = [i \in Src |-> None] /\ gpar = [i \in Src |-> None]
  /\ cache = {} /\ lock = 0 /\ ws = [w \in W |-> "free"]
  /\ cur = 0 /\ cl = "ask" /\ adv = "idle" /\ resets = 0

CNext ==
  \/ Issue \/ AdvLock \/ AdvFold
  \/ \E w \in W : Acquire(w) \/ FoldP(w) \/ FoldC(w) \/ Compare(w)

Next ==
  \/ (\E i \in Src : TagIt(i)) /\ UNCHANGED cvars
  \/ CNext /\ UNCHANGED hvars

Fairness ==
  /\ WF_cvars(Issue) /\ WF_cvars(AdvFold)
  /\ \A w \in W : WF_cvars(Acquire(w)) /\ WF_cvars(FoldP(w))
                  /\ WF_cvars(FoldC(w)) /\ WF_cvars(Compare(w))

Spec == Init /\ [][Next]_vars /\ Fairness
=============================================================================
