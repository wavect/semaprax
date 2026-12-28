### Guard returns and lexical exits

- A function may also end with `return value;`, guard with
  `if condition { return value; }`, or end in `if … else` or `match`, whose arms
  give a value or return ([acyclic returns](ACYCLIC-GUARD-RETURNS-V1.md)). The
  [lexical exits](LEXICAL-STRUCTURED-EXITS-V1.md) profile (qualification
  pending) admits `break;`, `continue;` and `return value;` as direct
  function/loop/control-block tails, such as `if done { break; };`. An exit
  guard is a statement boundary: with a normal arm use exact `else { 0 }`
  (its `;` is optional before another statement or the tail). A final `;`
  before `}` is `SPX-P106`; a next item starting with an operator is
  `SPX-T312` and one starting with `(` is `SPX-P202`, so bind it with `let`. Binding or extending a guard, a nonzero,
  bool, owning or borrowed normal arm, or an exit through general initializers,
  arguments, aggregate fields, return operands, closures, unsafe or yields
  functions is `SPX-T312`. A direct `match …;` statement may carry an exit when
  its normal result is Copy scalar (qualification pending). Nothing follows an
  unconditional exit. `continue` advances a source `for` exactly once; both
  target the nearest loop (`SPX-T313`). `return` keeps the declared result type
  and owning transfer (`SPX-T103`/`SPX-O104`). Public unit/bottom values
  remain closed. See `help language author:lexical-exits`.
- A `let` or assignment can use an `if` or `match` with exactly one arm giving a
  value when the others exit. See [returning arms](ACYCLIC-GUARD-RETURNS-V1.md#a-let-whose-other-arms-leave).
