------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* Design review of slang-member-lookup: unqualified call `h()` in a       *)
(* method of `struct S` in module `a`.                                      *)
(*                                                                         *)
(* Ground truth (Slang, conservative). slang-lookup.cpp `_lookUpInScopes`: *)
(* a callable hit does not stop the outward scope walk, and the facets of  *)
(* a type (body, visible extensions, bases) merge into one result.         *)
(* Overload resolution then ranks by argument conversion cost first. The   *)
(* resolver has no argument types, so the call targets X for every typing  *)
(* only when the candidate set over all levels is {X} and no source is     *)
(* unknown.                                                                *)
(*                                                                         *)
(* Universe (each bit of `cfg` is one fact of the tree):                    *)
(*   a: call site. Holds struct S (siteExt: an `extension S` whose type    *)
(*      lives in an imported module). Imports b and d; unresX: also an     *)
(*      import with no file. openA: an `#include`. extBaseSC:              *)
(*      `extension S : C {}` (a base, no method). freeA: free fn h.        *)
(*   b: types B and C. sBaseB: S : B. sBaseU: S : U, no file defines U.    *)
(*      bBaseC: B : C. cBaseB: C : B (cycle). bIface: B is an interface;   *)
(*      reqB: B has the bodiless requirement `h();` (no def in the facts). *)
(*      bodyB, bodyC, bodyS: the body defines h. freeB: free fn h.         *)
(*   d: imports b. extDB: `extension B { h }`. blanketD:                    *)
(*      `extension<T : I> T { h }` (Method d.T.h). dOwnS: a Method d.S.h   *)
(*      of a type that is not a.S: d's own `struct S`, or an `extension S` *)
(*      whose S resolves elsewhere (d cannot import a: import cycle).      *)
(*      freeD: free fn h.                                                  *)
(*   e: imports b; d imports e (plain), so e is not visible in a.          *)
(*      extEB: `extension B { h }` in e.                                   *)
(*                                                                         *)
(* Resolvers: Rule "D1" = design.md D1-D3 as written. Rule "Union" = the   *)
(* review proposal (review.md B1-B4).                                      *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS
    Rule,        \* "D1" or "Union"
    ImplFacts,   \* Union: the extractor records extension bases (Impl facts)
    HiddenFacts, \* Union: the extractor records bodiless members (requirements)
    UseVisited,  \* the base walk keeps a visited set
    OwnWins,     \* module scope: an own definition wins over imports
    TargetCheck, \* Union: an extension method counts by its resolved target
    Enabled      \* the bits of cfg that can be TRUE

Types == {"S", "B", "C", "U"}
NONE == "none"

VARIABLES cfg, todo, visited, steps
vars == <<cfg, todo, visited, steps>>

On(b) == b \in Enabled /\ cfg[b]
Opt(b, x) == IF On(b) THEN {x} ELSE {}

(* Bases of a type as Slang sees them: the declared bases and every base   *)
(* that a visible extension adds.                                          *)
TBases(t) ==
    CASE t = "S" -> Opt("sBaseB", "B") \cup Opt("sBaseU", "U") \cup Opt("extBaseSC", "C")
      [] t = "B" -> Opt("bBaseC", "C")
      [] t = "C" -> Opt("cBaseB", "B")
      [] OTHER   -> {}

(* Bases as the resolver reads them: Def::bases; extension bases only when *)
(* the facts hold them.                                                    *)
RBases(t) ==
    IF t = "S"
    THEN Opt("sBaseB", "B") \cup Opt("sBaseU", "U")
         \cup (IF Rule = "Union" /\ ImplFacts THEN Opt("extBaseSC", "C") ELSE {})
    ELSE TBases(t)

RECURSIVE TReach(_, _)
TReach(front, seen) ==
    IF front = {} THEN seen
    ELSE LET t == CHOOSE x \in front : TRUE
         IN TReach((front \ {t}) \cup (TBases(t) \ (seen \cup {t})), seen \cup {t})

Pick(set) == IF Cardinality(set) = 1 THEN CHOOSE x \in set : TRUE ELSE NONE

------------------------------------------------------------------------------
(* Ground truth *)
TF == TReach({"S"}, {})
TrueCands ==
    Opt("bodyS", "a.S.h")
    \cup (IF "B" \in TF THEN Opt("bodyB", "b.B.h") \cup Opt("reqB", "b.B.req")
                             \cup Opt("extDB", "d.B.h") ELSE {})
    \cup (IF "C" \in TF THEN Opt("bodyC", "b.C.h") ELSE {})
    \cup Opt("blanketD", "d.T.h")
    \cup Opt("freeA", "a.h") \cup Opt("freeB", "b.h") \cup Opt("freeD", "d.h")
    \* extEB: e is not imported into a's scope (importModuleIntoScope follows
    \* only __exported imports), so its extension is no candidate.
TrueUnknown == "U" \in TF \/ On("openA") \/ On("unresX")
Truth == IF TrueUnknown THEN NONE ELSE Pick(TrueCands)

------------------------------------------------------------------------------
(* Resolver after the base walk; V = visited types *)
ModCands ==
    IF OwnWins /\ On("freeA") THEN {"a.h"}
    ELSE Opt("freeA", "a.h") \cup Opt("freeB", "b.h") \cup Opt("freeD", "d.h")

BaseCands(V) ==
    (IF "B" \in V THEN Opt("bodyB", "b.B.h") \cup Opt("extDB", "d.B.h") ELSE {})
    \cup (IF "C" \in V THEN Opt("bodyC", "b.C.h") ELSE {})

(* design.md as written *)
D1Res(V) ==
    LET L1 == Opt("bodyS", "a.S.h") \cup Opt("dOwnS", "d.S.h") \* text match <top of m>.S.h
        walk == ~On("siteExt") /\ RBases("S") # {}             \* "P is a Class definition with bases"
        L2 == IF walk THEN BaseCands(V) ELSE {}
        d3 == ~On("openA") /\ ~On("unresX") /\ (walk => "U" \notin V)
    IN IF L1 # {} THEN Pick(L1)
       ELSE IF L2 # {} THEN Pick(L2)
       ELSE IF d3 THEN Pick(ModCands)
       ELSE NONE

(* review proposal: one candidate over all levels, closed world *)
UnionRes(V) ==
    LET \* TargetCheck: each Method named h in a visible module counts by the
        \* type that its parent name resolves to in that module: a facet gives
        \* a candidate, another type gives none (dOwnS), no type gives unknown
        \* (blanketD). Without it: the text match <top of m>.R.h of D2.
        textOnly == IF TargetCheck THEN {} ELSE Opt("dOwnS", "d.S.h")
        cands == Opt("bodyS", "a.S.h") \cup BaseCands(V) \cup ModCands \cup textOnly
        hidden == "B" \in V /\ (IF HiddenFacts THEN On("reqB") ELSE On("bIface"))
        unknown == On("openA") \/ On("unresX") \/ "U" \in V \/ hidden
                   \/ (TargetCheck /\ On("blanketD"))
    IN IF unknown THEN NONE ELSE Pick(cands)

Res(V) == IF Rule = "D1" THEN D1Res(V) ELSE UnionRes(V)

------------------------------------------------------------------------------
(* The base walk, step by step, so that termination is checked *)
Init ==
    /\ cfg \in {f \in [Enabled -> BOOLEAN] : ("reqB" \in Enabled /\ f["reqB"]) =>
                                              ("bIface" \in Enabled /\ f["bIface"])}
    /\ todo = RBases("S")
    /\ visited = {}
    /\ steps = 0

Step ==
    /\ todo # {}
    /\ LET t == CHOOSE x \in todo : TRUE
       IN IF UseVisited /\ t \in visited
          THEN /\ todo' = todo \ {t}
               /\ UNCHANGED <<visited, steps>>
          ELSE /\ visited' = visited \cup {t}
               /\ todo' = (todo \ {t}) \cup RBases(t)
               /\ steps' = steps + 1
    /\ UNCHANGED cfg

Done == todo = {} /\ UNCHANGED vars

Next == Step \/ Done
Spec == Init /\ [][Next]_vars /\ WF_vars(Step)

------------------------------------------------------------------------------
(* Properties *)
NoWrongCalls == todo = {} => (Res(visited) # NONE => Res(visited) = Truth)
WorkBound == steps <= Cardinality(Types)
Termination == <>(todo = {})
StepCap == steps <= 8   \* state constraint for the no-visited-set mutant

(* Witnesses: expected to FAIL, which shows that the rule still proves *)
NoFreeProof == todo = {} => Res(visited) \notin {"a.h", "b.h", "d.h"}
NoBaseProof == todo = {} => Res(visited) \notin {"b.B.h", "b.C.h", "d.B.h"}
=============================================================================
