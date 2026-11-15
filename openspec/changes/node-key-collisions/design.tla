------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* node-key-collisions D4: the rename lineage (crates/giraph/src/graph/    *)
(* lineage.rs, `pair`) in the first delta after the engine upgrade that    *)
(* puts the receiver type into the QN of a Go method (design D1).          *)
(*                                                                         *)
(* State: the base fold, written by the old engine (key of a method node:  *)
(* file and method name; methods of one name in one file merge, payload of *)
(* the lowest start line), and one commit that the new engine indexes      *)
(* (key: file, receiver type, method name). In that commit the user can    *)
(* also edit methods and git can report a rename of `util.go`.             *)
(*                                                                         *)
(* body_hash covers the whole method_declaration text (defs::body_hash),   *)
(* so two methods have one text only when receiver type, name, and body    *)
(* are equal: two packages with the same receiver type name.               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

Methods == {"wGrow", "wBump", "bBump", "aClose", "cClose"}

File == [m \in Methods |->
          CASE m \in {"wGrow", "wBump", "bBump"} -> "util.go"
            [] m = "aClose" -> "a/s.go"
            [] m = "cClose" -> "c/s.go"]
Recv == [m \in Methods |->
          CASE m \in {"wGrow", "wBump"} -> "Widget"
            [] m = "bBump" -> "Box"
            [] OTHER -> "server"]
Name == [m \in Methods |->
          CASE m = "wGrow" -> "Grow"
            [] m \in {"wBump", "bBump"} -> "Bump"
            [] OTHER -> "Close"]
Line == [m \in Methods |->
          CASE m = "wGrow" -> 12 [] m = "wBump" -> 13 [] m = "bBump" -> 19
            [] OTHER -> 5]

\* The text of a method in the base commit. `same`: aClose and cClose are
\* byte-identical (two packages, `func (s *server) Close() error { return nil }`).
Text0(variant) == [m \in Methods |->
          IF m \in {"aClose", "cClose"} /\ variant = "same"
            THEN <<"orig", "server.Close">>
            ELSE <<"orig", m>>]

\* A text that the upgrade commit can give to m: unchanged, a fresh edit, or a
\* copy of the base text of a method with the same receiver type and name.
TextChoices(m, variant) ==
  {Text0(variant)[m], <<"new", m>>}
    \cup {Text0(variant)[k] : k \in {k \in Methods : k # m /\ Recv[k] = Recv[m] /\ Name[k] = Name[m]}}

NewFile(m, renamed) == IF renamed /\ File[m] = "util.go" THEN "util2.go" ELSE File[m]

\* Old engine: node id = <<file, name>> (QN `<dir>.<name>`, equal signatures).
OldNodes == {<<File[m], Name[m]>> : m \in Methods}
OldMembers(o) == {m \in Methods : <<File[m], Name[m]>> = o}
Payload(o) == CHOOSE m \in OldMembers(o) : \A k \in OldMembers(o) : Line[m] <= Line[k]
OldOf(m) == <<File[m], Name[m]>>

\* New engine: node id = <<file, receiver, name>> (QN `<dir>.<Type>.<name>`).
NewId(m, renamed) == <<NewFile(m, renamed), Recv[m], Name[m]>>

VARIABLES phase, variant, text, renamed, edges
vars == <<phase, variant, text, renamed, edges>>

\* Every method changes its id, so every old method node is removed and
\* every new one is added (no same-id replace).
OldHash(o) == Text0(variant)[Payload(o)]

\* Case 1 (git rename util.go -> util2.go): equal (suffix, kind, sig). The old
\* suffix is <<name>>, the new one <<receiver, name>>: never equal.
Case1 ==
  {<<NewId(p[1], renamed), p[2]>> :
     p \in {p \in Methods \X OldNodes :
              /\ renamed
              /\ File[p[1]] = "util.go"
              /\ p[2][1] = "util.go"
              /\ <<p[2][2]>> = <<Recv[p[1]], Name[p[1]]>>}}

\* Case 2: (kind, body_hash) unique on both sides of the whole delta.
Case2(t, r) ==
  {<<NewId(p[1], r), p[2]>> :
     p \in {p \in Methods \X OldNodes :
              /\ OldHash(p[2]) = t[p[1]]
              /\ Cardinality({k \in Methods : t[k] = t[p[1]]}) = 1
              /\ Cardinality({q \in OldNodes : OldHash(q) = OldHash(p[2])}) = 1}}

AllTexts == UNION {TextChoices(m, v) : m \in Methods, v \in {"same", "diff"}}

Init ==
  /\ phase = "base"
  /\ variant \in {"same", "diff"}
  /\ text = Text0(variant)
  /\ renamed = FALSE
  /\ edges = {}

Upgrade ==
  /\ phase = "base"
  /\ phase' = "upgraded"
  /\ \E t \in [Methods -> AllTexts] :
        /\ \A m \in Methods : t[m] \in TextChoices(m, variant)
        /\ text' = t
        /\ \E r \in BOOLEAN :
              /\ renamed' = r
              \* Case 1 pairs nothing here (invariant Case1PairsNoMethod).
              /\ edges' = Case2(t, r)
  /\ UNCHANGED variant

Next == Upgrade \/ (phase = "upgraded" /\ UNCHANGED vars)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
MethodOf(id) == CHOOSE m \in Methods : NewId(m, renamed) = id
Edited(m) == text[m] # Text0(variant)[m]

\* A git rename in the same commit never pairs a Go method (Case 1 is empty).
Case1PairsNoMethod == phase = "upgraded" => Case1 = {}

\* Each new node has at most one lineage edge.
OneEdgePerNode == \A e1, e2 \in edges : e1[1] = e2[1] => e1 = e2

\* The corrected D4 statement: a method keeps its lineage exactly when the
\* commit does not edit it, it is the payload of its old node, and its text is
\* unique among the old nodes and among the new nodes.
LineageExactly ==
  phase = "upgraded" =>
    \A m \in Methods :
      (\E e \in edges : e[1] = NewId(m, renamed) /\ e[2] = OldOf(m))
        <=> ( /\ ~Edited(m)
              /\ m = Payload(OldOf(m))
              /\ Cardinality({k \in Methods : text[k] = text[m]}) = 1
              /\ Cardinality({o \in OldNodes : OldHash(o) = text[m]}) = 1 )

\* An edge that links two different methods exists only when the commit gave
\* the new method the base text of another method (same receiver type and name,
\* another package). Normal commits never have this case: an edited method
\* keeps its id there, so it is no lineage candidate.
CrossLinkOnlyByCopy ==
  \A e \in edges :
    LET m == MethodOf(e[1]) IN
      m \notin OldMembers(e[2]) => (Edited(m) /\ text[m] = Text0(variant)[Payload(e[2])])

\* TLC 2.19 (design.cfg): 210 distinct states, no error for Case1PairsNoMethod,
\* OneEdgePerNode, LineageExactly, CrossLinkOnlyByCopy.

\* Strict form; it fails. TLC: variant "diff", the upgrade commit swaps the
\* bodies of `func (s *server) Close()` in a/s.go and c/s.go; the delta then
\* has RENAMED_FROM a/s.go server.Close -> c/s.go Close and the reverse.
NoCrossMethodLineage == \A e \in edges : MethodOf(e[1]) \in OldMembers(e[2])

\* Strict continuity; it fails. TLC, with no edit: Box.Bump (member of the old
\* merged node, not its payload) and both byte-identical server.Close methods
\* get no RENAMED_FROM edge.
EveryUneditedMethodKeepsLineage ==
  phase = "upgraded" =>
    \A m \in Methods : ~Edited(m) => \E e \in edges : e[1] = NewId(m, renamed)
=============================================================================
