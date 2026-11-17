------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-orientation-report, design D6 and D7: the tool graph_report and the *)
(* command giraph report.                                                  *)
(*                                                                         *)
(* Source commit 1 has an accepted tag at the start. A user commits source *)
(* commit 2. The post-commit hook tags it later. The graph commit of an    *)
(* accepted tag of source commit s is s.                                   *)
(*                                                                         *)
(* The tool resolves the view by view::resolve: the tag of HEAD (exact),   *)
(* else the tag of the nearest tagged first-parent ancestor (not exact).   *)
(* It loads the Projection from its own read transaction (R1), then takes  *)
(* Communities from the memo of add-community-detection when the memo key *)
(* is its graph commit, else it runs detect on the same Projection.        *)
(* Other committed-only calls can fill the memo with another key at any    *)
(* time; the community model checks that a memo entry is sound.           *)
(*                                                                         *)
(* The command (D6) resolves the rev to its accepted tag only. CmdOutcome  *)
(* is its result if a user runs it now at source commit s.                 *)
(***************************************************************************)
EXTENDS Naturals

NoRev == 0
Error == 99

VARIABLES src,     \* source HEAD
          tagged,  \* source commits with an accepted tag
          memo,    \* key of the community memo (its value is detect(key))
          tpc,     \* phase of the tool call
          tat,     \* source HEAD that the tool call saw
          tgraph,  \* graph commit of the view of the tool call
          texact,  \* view.exact of the tool call
          tproj,   \* graph commit of the Projection of the tool call
          tcomm    \* graph commit of the Communities of the tool call

vars == <<src, tagged, memo, tpc, tat, tgraph, texact, tproj, tcomm>>

TypeOK ==
    /\ src \in {1, 2} /\ tagged \subseteq {1, 2} /\ 1 \in tagged
    /\ memo \in {NoRev, 1, 2}
    /\ tpc \in {"idle", "resolved", "loaded", "done"}
    /\ tat \in {NoRev, 1, 2} /\ tgraph \in {NoRev, 1, 2} /\ texact \in BOOLEAN
    /\ tproj \in {NoRev, 1, 2} /\ tcomm \in {NoRev, 1, 2}

Init ==
    /\ src = 1 /\ tagged = {1} /\ memo = NoRev
    /\ tpc = "idle" /\ tat = NoRev /\ tgraph = NoRev /\ texact = FALSE
    /\ tproj = NoRev /\ tcomm = NoRev

CmdOutcome(s) == IF s \in tagged THEN s ELSE Error

Commit ==
    /\ src = 1 /\ src' = 2
    /\ UNCHANGED <<tagged, memo, tpc, tat, tgraph, texact, tproj, tcomm>>

Hook ==
    /\ src = 2 /\ 2 \notin tagged /\ tagged' = tagged \cup {2}
    /\ UNCHANGED <<src, memo, tpc, tat, tgraph, texact, tproj, tcomm>>

(* communities, get_community, bridges, or graph_report of another call. *)
OtherCall ==
    /\ memo' \in tagged \ {memo}
    /\ UNCHANGED <<src, tagged, tpc, tat, tgraph, texact, tproj, tcomm>>

TResolve ==
    /\ tpc \in {"idle", "done"}
    /\ tat' = src
    /\ IF src \in tagged
          THEN tgraph' = src /\ texact' = TRUE
          ELSE tgraph' = 1 /\ texact' = FALSE
    /\ tproj' = NoRev /\ tcomm' = NoRev
    /\ tpc' = "resolved"
    /\ UNCHANGED <<src, tagged, memo>>

(* report::inputs on the overlay with empty records over the read *)
(* transaction that read_at pins to the graph commit of the view.  *)
TLoad ==
    /\ tpc = "resolved"
    /\ tproj' = tgraph
    /\ tpc' = "loaded"
    /\ UNCHANGED <<src, tagged, memo, tat, tgraph, texact, tcomm>>

(* Memo hit by key, else detect on the same Projection and a put. Then page. *)
TPage ==
    /\ tpc = "loaded"
    /\ IF memo = tgraph
          THEN tcomm' = memo /\ UNCHANGED memo
          ELSE tcomm' = tproj /\ memo' = tgraph
    /\ tpc' = "done"
    /\ UNCHANGED <<src, tagged, tat, tgraph, texact, tproj>>

Next == Commit \/ Hook \/ OtherCall \/ TResolve \/ TLoad \/ TPage

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* One page holds one graph commit: hubs, cycles, and communities agree. *)
PageConsistent ==
    tpc = "done" => (tproj = tgraph /\ tcomm = tgraph)

(* Spec scenario "Same page as the command", as written: at the same source *)
(* commit, the tool page and the command page come from one graph commit.  *)
ParityAsWritten ==
    (tpc = "done" /\ tat = src) => CmdOutcome(src) = tgraph

(* The fix: the scenario holds when view.exact is true. *)
ParityExact ==
    (tpc = "done" /\ texact /\ tat = src) => CmdOutcome(src) = tgraph
=============================================================================
