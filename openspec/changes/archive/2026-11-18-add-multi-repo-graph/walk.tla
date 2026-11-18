------------------------------- MODULE walk -------------------------------
(***************************************************************************)
(* add-multi-repo-graph D7: the `impact` walk with `dependents: true`.     *)
(*                                                                         *)
(* Claim of D7: the walk visits each repository once, in the topological   *)
(* order of D2, and gives each node its exact smallest depth, because a    *)
(* link goes only from a dependent to a dependency and the dependencies    *)
(* have no cycle. The reference is one breadth-first search over the union *)
(* of all graphs, with a link edge only along a declared dependency.       *)
(*                                                                         *)
(* G is every possible edge set over a small universe (chosen in Init), so *)
(* TLC checks the claim for each graph. Budgets (IMPACT_MAX, name edges)   *)
(* are out of scope: a cut part is not exact by design.                    *)
(*                                                                         *)
(* Naive = TRUE models the direct port of `query::impact`, which puts the  *)
(* whole start set into `seen`: a seed keeps its link depth even when a    *)
(* shallower seed of the same repository reaches it in fewer steps.        *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS Naive, CliDeps

ASSUME Naive \in BOOLEAN /\ CliDeps \in {"app", "app+core"}

Core  == {"c1", "c2", "c3"}
App   == {"a1", "a2"}
Cli   == {"l1"}
Nodes == Core \cup App \cup Cli
RepoOf(n) == IF n \in Core THEN "core" ELSE IF n \in App THEN "app" ELSE "cli"
DepsOf(r) ==
    CASE r = "core" -> {}
      [] r = "app"  -> {"core"}
      [] r = "cli"  -> IF CliDeps = "app" THEN {"app"} ELSE {"app", "core"}

Start == "c1"   \* the start node, in the home repository core
Limit == 3      \* the `depth` argument
Inf   == 99

\* <<u, v>>: node u has an edge to v (a node edge inside one repository, or
\* a name edge whose to_name matches v). `impact` of v reaches u in one step.
Fixed == {<<"c2", "c1">>, <<"c3", "c2">>}
Cand  == {<<"a1", "a2">>, <<"a2", "a1">>} \cup (App \X Core) \cup (Cli \X App) \cup (Cli \X Core)

VARIABLE G

Init == G \in {Fixed \cup S : S \in SUBSET Cand}
Next == UNCHANGED G

Min(S) == CHOOSE m \in S : \A x \in S : m <= x

-----------------------------------------------------------------------------
(* Reference: one BFS over the union, links only along declared deps.     *)

Allowed(e) == RepoOf(e[1]) = RepoOf(e[2]) \/ RepoOf(e[2]) \in DepsOf(RepoOf(e[1]))
AG == {e \in G : Allowed(e)}

RECURSIVE Lvl(_)
Lvl(k) == IF k = 0 THEN {Start}
          ELSE Lvl(k - 1) \cup {e[1] : e \in {x \in AG : x[2] \in Lvl(k - 1)}}

RefD(n) == IF n \in Lvl(Limit) THEN Min({k \in 0..Limit : n \in Lvl(k)}) ELSE Inf

-----------------------------------------------------------------------------
(* The design walk: core, then app, then cli (dependencies first).         *)

Intra(r) == {e \in G : RepoOf(e[1]) = r /\ RepoOf(e[2]) = r}

RECURSIVE ILvl(_, _, _)
ILvl(r, s, k) == IF k = 0 THEN {s}
                 ELSE ILvl(r, s, k - 1) \cup {e[1] : e \in {x \in Intra(r) : x[2] \in ILvl(r, s, k - 1)}}

Dist(r, s, n) == IF n \in ILvl(r, s, Limit) THEN Min({k \in 0..Limit : n \in ILvl(r, s, k)}) ELSE Inf

\* impact_seeded inside r: each node gets the smallest seed depth plus the
\* steps from that seed (a seed enters the walk at its own level).
Exact(r, seeds, n) ==
    LET c == {seeds[s] + Dist(r, s, n) : s \in DOMAIN seeds} \cap 0..Limit
    IN IF c = {} THEN Inf ELSE Min(c)

\* The direct port: every seed is in `seen` from the start.
Ported(r, seeds, n) == IF n \in DOMAIN seeds THEN seeds[n] ELSE Exact(r, seeds, n)

Walk(r, seeds, n) == IF Naive THEN Ported(r, seeds, n) ELSE Exact(r, seeds, n)

\* links_to: the seeds of r from the reached nodes (depth below the limit)
\* of the repositories that r lists, with 1 + the smallest target depth.
LinkHits(r, D(_)) ==
    {e \in G : RepoOf(e[1]) = r /\ RepoOf(e[2]) \in DepsOf(r) /\ D(e[2]) < Limit}
Seeds(r, D(_)) ==
    LET h == LinkHits(r, D) IN
    [u \in {e[1] : e \in h} |-> Min({D(e[2]) + 1 : e \in {x \in h : x[1] = u}})]

DCore(n) == Walk("core", [s \in {Start} |-> 0], n)
DApp(n)  == Walk("app", Seeds("app", DCore), n)
DUp(n)   == IF n \in Core THEN DCore(n) ELSE DApp(n)
DCli(n)  == Walk("cli", Seeds("cli", DUp), n)
DOf(n)   == IF n \in Core THEN DCore(n) ELSE IF n \in App THEN DApp(n) ELSE DCli(n)

\* D7: the depth of each node is exact.
WalkExact == \A n \in Nodes : DOf(n) = RefD(n)
=============================================================================
