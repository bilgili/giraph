---------------------------- MODULE design ----------------------------
(***************************************************************************)
(* slang-first-class, design D5: the Slang import probe, `__exported`      *)
(* re-export following, and incremental re-resolution (spec requirements   *)
(* "Dependent re-resolution" and "Fold equals full index").                *)
(*                                                                         *)
(* Tree: three directories R (tree top), S = R/s, C = S/c. A path is       *)
(* <<dir, module, spelling>>. Spelling 1 is the module text as written     *)
(* (`a_b.slang`), spelling 2 is the `_`-to-`-` name (`a-b.slang`).         *)
(* The importer P = C/p.slang holds `import m;` and calls `n()`.           *)
(*                                                                         *)
(* Every present file is resolved. Its partition keeps the resolution and  *)
(* the probe set (the `Dep` records of graph/build.rs) of its last         *)
(* rebuild. A commit flips up to MaxEdits bits: the presence of a file,    *)
(* an `__exported import` line, or a definition of `n`. The delta rebuilds *)
(* every changed file and every file whose recorded probes meet the        *)
(* changed set (graph/affected.rs, dep rule). Files that are not affected  *)
(* keep their old partition.                                               *)
(*                                                                         *)
(* Main invariant: after every commit the fold equals a full index of the  *)
(* commit (resolutions and dependency sets).                               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets, Sequences, TLC

CONSTANTS
    VisitedSet,      \* TRUE: re-export closure with a visited set.
                     \* FALSE: depth-first walk to MaxDepth, no visited set (D5 text).
    MaxDepth,        \* MAX_DEPTH of resolve.rs (16).
    RecordAll,       \* TRUE: every probe, present or absent, is a dep (D5).
                     \* FALSE: mutant, only the files found are deps.
    RecordReexport,  \* TRUE: the probes made while following a re-export are deps
                     \* of the importer. FALSE: mutant, they are dropped.
    MaxEdits         \* 2 or 3 edits per commit.

Dirs == {"R", "S", "C"}
Chain(d) == CASE d = "C" -> <<"C", "S", "R">>
              [] d = "S" -> <<"S", "R">>
              [] d = "R" -> <<"R">>
Mods == {"p", "m", "x"}

P   == <<"C", "p", 1>>   \* s/c/p.slang, the importer
MC  == <<"C", "m", 1>>   \* s/c/m.slang, the nearer module
MS  == <<"S", "m", 1>>   \* s/m.slang
MS2 == <<"S", "m", 2>>   \* s/m.slang under the `_`-to-`-` spelling
MR  == <<"R", "m", 1>>   \* m.slang at the tree top
XS  == <<"S", "x", 1>>   \* s/x.slang
XR  == <<"R", "x", 1>>   \* x.slang at the tree top
Files == {P, MC, MS, MS2, MR, XS, XR}
NONE == <<"-", "-", 0>>

Togglable   == Files \ {P}
\* <<f, mod>>: file f holds `__exported import mod;`. MS and XS can form a cycle.
ExportLines == {<<MC, "x">>, <<MS, "x">>, <<XS, "m">>, <<XR, "m">>}
VarDefs     == {MC, XS}          \* files whose definition of `n` a commit can flip
FixedDefs   == {MS2, MR, XR}     \* files that always define `n`

Edits == {[k |-> "pres", f |-> f, mod |-> "-"] : f \in Togglable}
    \cup {[k |-> "ex", f |-> b[1], mod |-> b[2]] : b \in ExportLines}
    \cup {[k |-> "def", f |-> f, mod |-> "-"] : f \in VarDefs}

Commits == IF MaxEdits = 2
           THEN {{a, b} : a \in Edits, b \in Edits}
           ELSE {{a, b, c} : a \in Edits, b \in Edits, c \in Edits}

Dir(f) == f[1]

(* D5 import_file: for `import mod;` in directory d, probe each directory  *)
(* of Chain(d), nearest first, spelling 1 then spelling 2. The first       *)
(* present path wins. The probes are the paths read up to the winner.      *)
ProbeSeq(d, mod) ==
    [i \in 1..(2 * Len(Chain(d))) |->
        <<Chain(d)[(i + 1) \div 2], mod, IF i % 2 = 1 THEN 1 ELSE 2>>]

Lookup(pr, d, mod) ==
    LET s    == ProbeSeq(d, mod)
        hits == {i \in 1..Len(s) : s[i] \in pr}
        k    == IF hits = {} THEN 0 ELSE CHOOSE i \in hits : \A j \in hits : i <= j
    IN [w      |-> IF k = 0 THEN NONE ELSE s[k],
        probes |-> {s[i] : i \in 1..(IF k = 0 THEN Len(s) ELSE k)}]

Plain(f)     == IF f = P THEN {"m"} ELSE {}
Exp(e, f)    == {mod \in Mods : <<f, mod>> \in e}
Imps(e, f)   == Plain(f) \cup Exp(e, f)
Defines(d, f) == f \in (d \cup FixedDefs)

Direct(pr, e, f)     == {Lookup(pr, Dir(f), mod) : mod \in Imps(e, f)}
\* A re-exported import resolves from the directory of the re-exporting file g.
ExpLookups(pr, e, g) == {Lookup(pr, Dir(g), mod) : mod \in Exp(e, g)}
Winners(L)           == {l.w : l \in L} \ {NONE}
LookupProbes(L)      == UNION {l.probes : l \in L}

(* Re-export closure with a visited set: least fixed point, at most        *)
(* Cardinality(Files) rounds.                                              *)
Step(pr, e, S) == S \cup UNION {Winners(ExpLookups(pr, e, g)) : g \in S}
RECURSIVE Fix(_, _, _, _)
Fix(pr, e, S, k) ==
    IF k = 0 THEN S
    ELSE LET T == Step(pr, e, S) IN IF T = S THEN S ELSE Fix(pr, e, T, k - 1)
Closure(pr, e, f) == Fix(pr, e, Winners(Direct(pr, e, f)), Cardinality(Files))

(* D5 as written: depth-first, `MAX_DEPTH` hops, no visited set.           *)
RECURSIVE Reach(_, _, _, _)
Reach(pr, e, g, k) ==
    {g} \cup (IF k = 0 THEN {}
              ELSE UNION {Reach(pr, e, h, k - 1) : h \in Winners(ExpLookups(pr, e, g))})
RECURSIVE Visits(_, _, _, _)
RECURSIVE SumVisits(_, _, _, _)
Visits(pr, e, g, k) ==
    1 + (IF k = 0 THEN 0 ELSE SumVisits(pr, e, Winners(ExpLookups(pr, e, g)), k - 1))
SumVisits(pr, e, S, k) ==
    IF S = {} THEN 0
    ELSE LET h == CHOOSE y \in S : TRUE
         IN Visits(pr, e, h, k) + SumVisits(pr, e, S \ {h}, k)

DfsVisible(pr, e, f) == UNION {Reach(pr, e, g, MaxDepth) : g \in Winners(Direct(pr, e, f))}
Visible(pr, e, f)    == IF VisitedSet THEN Closure(pr, e, f) ELSE DfsVisible(pr, e, f)
VisitCount(pr, e, f) == IF VisitedSet THEN Cardinality(Closure(pr, e, f))
                        ELSE SumVisits(pr, e, Winners(Direct(pr, e, f)), MaxDepth)

(* The paths the resolver of f reads through ModuleView::facts.            *)
AllProbes(pr, e, f) ==
    LookupProbes(Direct(pr, e, f))
    \cup (IF RecordReexport
          THEN UNION {LookupProbes(ExpLookups(pr, e, g)) : g \in Visible(pr, e, f)}
          ELSE Visible(pr, e, f))
\* graph/build.rs drops the self-probe.
DepsOf(pr, e, f) ==
    (IF RecordAll THEN AllProbes(pr, e, f)
     ELSE Winners(Direct(pr, e, f)) \cup Visible(pr, e, f)) \ {f}

(* D5 scope + D6: an own definition wins; else exactly one visible module   *)
(* that defines `n` gives the target; zero or two give no target (USAGE).   *)
CallTarget(pr, e, d, f) ==
    IF Defines(d, f) THEN f
    ELSE LET C == {g \in Visible(pr, e, f) : Defines(d, g)} \ {f}
         IN IF Cardinality(C) = 1 THEN CHOOSE g \in C : TRUE ELSE NONE

Res(pr, e, d, f) ==
    [imports |-> [mod \in Imps(e, f) |-> Lookup(pr, Dir(f), mod).w],
     call    |-> CallTarget(pr, e, d, f)]
NoRes == [imports |-> [mod \in {} |-> NONE], call |-> <<"absent", "absent", 0>>]

Full(pr, e, d)     == [f \in Files |-> IF f \in pr THEN Res(pr, e, d, f) ELSE NoRes]
FullDeps(pr, e, d) == [f \in Files |-> IF f \in pr THEN DepsOf(pr, e, f) ELSE {}]

VARIABLES present, ex, df, fres, fdeps
vars == <<present, ex, df, fres, fdeps>>

Init ==
    /\ present \in {T \cup {P} : T \in SUBSET Togglable}
    /\ ex \in SUBSET ExportLines
    /\ df \in SUBSET VarDefs
    /\ fres = Full(present, ex, df)
    /\ fdeps = FullDeps(present, ex, df)

Flip(S, T) == (S \ T) \cup (T \ S)
Content(e, d, f) == <<Exp(e, f), Defines(d, f)>>

Commit(E) ==
    LET pr2 == Flip(present, {x.f : x \in {y \in E : y.k = "pres"}})
        e2  == Flip(ex, {<<x.f, x.mod>> : x \in {y \in E : y.k = "ex"}})
        d2  == Flip(df, {x.f : x \in {y \in E : y.k = "def"}})
        \* git: a path is changed when it appears, disappears, or its blob changes.
        changed  == {f \in Files : (f \in present) # (f \in pr2)}
                    \cup {f \in present \cap pr2 : Content(ex, df, f) # Content(e2, d2, f)}
        \* affected.rs dep rule: one step over the recorded deps.
        affected == changed \cup {f \in Files : fdeps[f] \cap changed # {}}
    IN /\ present' = pr2
       /\ ex' = e2
       /\ df' = d2
       /\ fres' = [f \in Files |->
                     IF f \notin pr2 THEN NoRes
                     ELSE IF f \in affected THEN Res(pr2, e2, d2, f) ELSE fres[f]]
       /\ fdeps' = [f \in Files |->
                     IF f \notin pr2 THEN {}
                     ELSE IF f \in affected THEN DepsOf(pr2, e2, f) ELSE fdeps[f]]

Next == \E E \in Commits : Commit(E)
Spec == Init /\ [][Next]_vars

----------------------------------------------------------------------------
(* Invariants *)

\* "Fold equals full index": resolutions and dependency sets.
FoldEqualsFull ==
    /\ fres = Full(present, ex, df)
    /\ fdeps = FullDeps(present, ex, df)

\* Termination and cost: the re-export walk visits each module at most once.
WorkBound == \A f \in present : VisitCount(present, ex, f) <= Cardinality(Files)

\* The closure bound (Cardinality(Files) rounds) reaches the fixed point.
ClosureIsFixpoint ==
    \A f \in present : Step(present, ex, Closure(present, ex, f)) = Closure(present, ex, f)

\* The D5 depth-first walk and the closure see the same modules when no
\* re-export chain is longer than MaxDepth.
DfsMatchesClosure ==
    \A f \in present : DfsVisible(present, ex, f) = Closure(present, ex, f)

\* Spec scenario "Slang nearer module wins".
NearerWins == MC \in present => Lookup(present, "C", "m").w = MC

=============================================================================
