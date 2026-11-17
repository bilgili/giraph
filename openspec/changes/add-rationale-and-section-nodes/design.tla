------------------------------- MODULE design -------------------------------
(***************************************************************************)
(* add-rationale-and-section-nodes: the tool get_text (design D6) against  *)
(* the watcher and the user.                                               *)
(*                                                                         *)
(* The extraction part of the change is pure per-file code, and each new   *)
(* edge stays in its partition. The new behaviour with an interleaving is  *)
(* get_text: it takes the span of a node from the view (the fold plus the  *)
(* working delta), and then reads bytes from the disk (a node of the       *)
(* working delta) or from the blob at graph_source (every other node). The *)
(* watcher writes WORKING.jsonl from the disk some time after an edit      *)
(* (debounce 200 ms to 1 s, then the cycle), so the disk can move ahead of *)
(* the span. This model checks that a returned text is the text of the     *)
(* span that the view holds.                                               *)
(*                                                                         *)
(* Abstraction:                                                            *)
(* - One file with one node. Version 0 is the HEAD blob (= graph_source;   *)
(*   the working delta applies only to an exact view). An edit moves the   *)
(*   node span, so a version > 0 puts the node in add_nodes.               *)
(* - snap: the version that WORKING.jsonl holds (NoW: no working delta).   *)
(* - Start: Server::call_once resolves the view and the working records;   *)
(*   the validator (Overlay::new) can reject them.                         *)
(* - Read: the blocking read and text_of.                                  *)
(* - crlf: the file has CRLF lines under a clean rule (text=auto or eol),  *)
(*   so the watcher indexes the cleaned bytes (watch/overlay.rs clean).    *)
(*                                                                         *)
(* Constants of the fix:                                                   *)
(*   Check         - compare hash16 of the bytes read with body_hash of    *)
(*                   the File node of the node file in the view.           *)
(*   ClearOnReject - take the working id set after the validator accepts  *)
(*                   the records, empty when it rejects them.              *)
(*   CleanRead     - read the disk through the clean rule of the watcher.  *)
(*                                                                         *)
(* Variants (run from a scratch copy; not kept here):                      *)
(*   D6 as written (Check = FALSE, ClearOnReject = FALSE, CleanRead =      *)
(*   FALSE) -> TextMatchesSpan fails: Cycle, Edit, Start, Read returns the *)
(*   new disk lines under the old span.                                    *)
(*   Check = TRUE, ClearOnReject = FALSE -> NoSpuriousError fails: a       *)
(*   rejected working delta still sends the read to the disk.              *)
(*   Check = TRUE, CleanRead = FALSE -> NoSpuriousError fails on a CRLF    *)
(*   file.                                                                 *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS MaxV, Check, ClearOnReject, CleanRead

ASSUME MaxV \in Nat \ {0} /\ Check \in BOOLEAN /\ ClearOnReject \in BOOLEAN /\ CleanRead \in BOOLEAN

Vers == 0..MaxV
NoW == MaxV + 1
Res == [st : {"none", "ok", "err"}, span : Vers, bytes : Vers, avail : BOOLEAN]
Idle == [st |-> "none", span |-> 0, bytes |-> 0, avail |-> TRUE]

VARIABLES disk,   \* the version of the file on disk
          snap,   \* the version in WORKING.jsonl, or NoW
          crlf,   \* the file has CRLF under a clean rule
          pc,     \* "idle" or "read": the state of one get_text call
          spanV,  \* the version that the span of the node in the view comes from
          inSet,  \* the node id is in the working id set
          res     \* the last result of get_text

vars == <<disk, snap, crlf, pc, spanV, inSet, res>>

Init == /\ disk = 0
        /\ snap = NoW
        /\ crlf \in BOOLEAN
        /\ pc = "idle"
        /\ spanV = 0
        /\ inSet = FALSE
        /\ res = Idle

\* The user or an agent edits the file (a revert to 0 included).
Edit == /\ disk' \in Vers \ {disk}
        /\ UNCHANGED <<snap, crlf, pc, spanV, inSet, res>>

\* watch::cycle: WORKING.jsonl from the disk, or no file for an empty delta.
Cycle == /\ snap' = IF disk = 0 THEN NoW ELSE disk
         /\ UNCHANGED <<disk, crlf, pc, spanV, inSet, res>>

\* call_once: view, working records, validator, query::node.
Start == /\ pc = "idle"
         /\ \E valid \in BOOLEAN :
              LET applied == snap # NoW /\ valid
              IN /\ spanV' = IF applied THEN snap ELSE 0
                 /\ inSet' = IF ClearOnReject THEN applied ELSE snap # NoW
         /\ pc' = "read"
         /\ res' = Idle
         /\ UNCHANGED <<disk, snap, crlf>>

\* The read on the blocking pool, the check, and text_of.
Read == /\ pc = "read"
        /\ LET b      == IF inSet THEN disk ELSE 0
               rawBad == inSet /\ crlf /\ ~CleanRead
               ok     == ~Check \/ (b = spanV /\ ~rawBad)
           IN res' = [st    |-> IF ok THEN "ok" ELSE "err",
                      span  |-> spanV,
                      bytes |-> b,
                      avail |-> (spanV = 0 \/ disk = spanV)]
        /\ pc' = "idle"
        /\ UNCHANGED <<disk, snap, crlf, spanV, inSet>>

Next == Edit \/ Cycle \/ Start \/ Read

Spec == Init /\ [][Next]_vars

TypeOK == /\ disk \in Vers
          /\ snap \in Vers \cup {NoW}
          /\ crlf \in BOOLEAN
          /\ pc \in {"idle", "read"}
          /\ spanV \in Vers
          /\ inSet \in BOOLEAN
          /\ res \in Res

\* Safety: a returned text is the text of the span that the view holds.
TextMatchesSpan == res.st = "ok" => res.bytes = res.span

\* No error when the text of the span was there to read: the HEAD blob for
\* a HEAD node, or an unchanged disk for a node of the working delta.
NoSpuriousError == res.st = "err" => ~res.avail
=============================================================================
