---------------------------- MODULE design ----------------------------
(***************************************************************************)
(* Design review of add-agent-install D4 (task 1.2): the marker editor.    *)
(*                                                                         *)
(* A text is a sequence of tokens:                                         *)
(*   "a"  one byte of user text (not a line break)                         *)
(*   "N"  one line break                                                   *)
(*   "B"  the giraph block lines (begin, body, end) as one opaque line;    *)
(*        the block always ends with its own line break, so it is <<B, N>> *)
(*                                                                         *)
(* TLC checks every user text up to MaxLen tokens, and every user edit     *)
(* that appends text after the block (a user adds a line at the end of     *)
(* CLAUDE.md after the install). The state never changes: the checks are   *)
(* invariants of the initial states.                                       *)
(*                                                                         *)
(* Fix = FALSE: D4 as written. remove() also deletes the one line break    *)
(* before the begin line whenever the begin line is not at offset 0.       *)
(* Fix = TRUE: remove() deletes that line break only when the block ends   *)
(* the text (nothing follows the end line).                                *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS MaxLen, MaxEdit, Fix

UserTok == {"a", "N"}

Texts(n) == UNION {[1..k -> UserTok] : k \in 0..n}

Block == <<"B", "N">>

Has(t) == \E i \in 1..Len(t) : t[i] = "B"

At(t) == CHOOSE i \in 1..Len(t) : t[i] = "B"

(* D4 upsert: present -> no change (same body); absent and empty -> the    *)
(* block; absent and not empty -> text + one line break + the block.       *)
Upsert(t) ==
    IF Has(t) THEN t
    ELSE IF t = <<>> THEN Block
    ELSE t \o <<"N">> \o Block

(* D4 remove: delete from the begin line to the end of the end line, with  *)
(* its line break, and maybe the one line break before the begin line.     *)
Remove(t) ==
    IF ~Has(t) THEN t
    ELSE LET i == At(t)
             after == SubSeq(t, i + 2, Len(t))
             dropBreak == i > 1 /\ (~Fix \/ after = <<>>)
         IN IF dropBreak THEN SubSeq(t, 1, i - 2) \o after
            ELSE SubSeq(t, 1, i - 1) \o after

(* The lines of a text that hold user bytes, as their lengths, in order.   *)
(* A join of two lines changes this sequence.                              *)
RECURSIVE LinesFrom(_, _, _)
LinesFrom(t, i, cur) ==
    IF i > Len(t)
    THEN (IF cur > 0 THEN <<cur>> ELSE <<>>)
    ELSE IF t[i] = "N"
         THEN (IF cur > 0 THEN <<cur>> ELSE <<>>) \o LinesFrom(t, i + 1, 0)
         ELSE LinesFrom(t, i + 1, cur + 1)
Lines(t) == LinesFrom(t, 1, 0)

VARIABLES text, edit

Init ==
    /\ text \in Texts(MaxLen)
    /\ edit \in Texts(MaxEdit)

Next == UNCHANGED <<text, edit>>

Spec == Init /\ [][Next]_<<text, edit>>

(* The round trip of the spec: install, then uninstall, gives the bytes.   *)
RoundTrip == Remove(Upsert(text)) = text

(* "A second run changes no byte."                                         *)
Idempotent == Upsert(Upsert(text)) = Upsert(text)

(* A second install after a user edit changes no byte.                     *)
EditKept == Upsert(Upsert(text) \o edit) = Upsert(text) \o edit

(* Uninstall after a user edit keeps every user line as a line: no two     *)
(* user lines become one line.                                             *)
NoLineJoin == Lines(Remove(Upsert(text) \o edit)) = Lines(text) \o Lines(edit)
=============================================================================
