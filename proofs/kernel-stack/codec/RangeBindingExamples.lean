import RangeBinding

/- Executable model controls corresponding to range_bindings.rs.
   The inventories are supplied by hand. These examples do not establish
   that any compiler traversal constructs them from source. -/
namespace RangeBinding.Examples
open RangeExpression

private def i64 : Span := (-(2^63), 2^63 - 1)
private def usize : Span := (0, 2^64 - 1)

-- Only expression entries test the depth limit. The enclosing operation
-- queries its two operands at depth 1, threading the cache left to right.
private def num (v : Int) : Query := .expr (.literal v)
private def place (i : Nat) : Query := .expr (.binding i)
private def elide (t : Span) (defs : Inventory) (op : Op) (a b : Query) : Bool :=
  let left := infer t defs 128 a 1 (fun _ => none)
  let right := infer t defs 128 b 1 left.2
  RangeExpression.skip t left.1 right.1 op

private def selfWrite (op : Op) (k : Int) : Inventory
  | 0 => some (writes (num 1) [.expr (.binary op (place 0) (num k))])
  | _ => none

#guard !(elide i64 (selfWrite .add 1) .add (place 0) (num 1))
#guard !(elide i64 (selfWrite .add 1) .mul (place 0) (num 2))
#guard elide i64 (selfWrite .rem 8) .rem (place 0) (num 8)
#guard elide i64 (selfWrite .rem 8) .add (place 0) (num 1)

private def mutualWrites : Inventory
  | 0 => some (writes (num 1) [place 1])
  | 1 => some (writes (num 2) [place 0])
  | _ => none

#guard !(elide usize mutualWrites .add (place 0) (place 1))

-- At v46 the literal is visited at depth 48, at v47 it is beyond the
-- cutoff. Both chains use fewer than 128 recursive calls along any path.
private def chain : Inventory
  | 0 => some (writes (num 1) [])
  | n + 1 => some (writes (place n) [])

#guard elide i64 chain .add (place 46) (num 1)
#guard !(elide i64 chain .add (place 47) (num 1))

-- ID 0 is c, ID 1 is i in "while c < MAX { let i = c; c = c + 1; ... }".
-- The step itself is justified by the guard separately. A second counter
-- write loses both special summaries. A write to i loses only the copy.
private def loopDefs (t : Span) (writeCounter writeCopy : Bool) : Inventory
  | 0 =>
    let first := num (t.2 - 1)
    let limit := num t.2
    if writeCounter then
      some (writes first [.expr (.binary .add (place 0) (num 1)), limit])
    else some (.counter first limit)
  | 1 =>
    if writeCopy then some (writes (place 0) [num t.2])
    else if writeCounter then some (writes (place 0) [])
    else some (.copy 0)
  | _ => none

private def loopChecks (t : Span) (wc wi expectRaw : Bool) : Bool :=
  let defs := loopDefs t wc wi
  (elide t defs .add (place 1) (num 1) == expectRaw) &&
    !(elide t defs .add (place 0) (num 2))

#guard loopChecks i64 false false true
#guard loopChecks i64 true false false
#guard loopChecks i64 false true false
#guard loopChecks usize false false true
#guard loopChecks usize true false false
#guard loopChecks usize false true false

-- Removing the last store licenses an operation which actually fails on
-- the lost value. This is a control for the inventory premise.
private def stores (updates : List Query) : Inventory
  | 0 => some (writes (num 1) updates)
  | _ => none

private def omission (t : Span) (op : Op) (v : Int) : Bool :=
  elide t (stores [num 1]) op (place 0) (num 1) &&
    !(elide t (stores [num 1, num v]) op (place 0) (num 1)) &&
    (checked t op v 1 == none)

#guard omission i64 .add i64.2
#guard omission i64 .sub i64.1
#guard omission usize .add usize.2
#guard omission usize .sub usize.1
-- A store nested inside another initializer is still a write to ID 0.
#guard !(elide i64 (stores [num i64.2]) .add (place 0) (num 1))

end RangeBinding.Examples
