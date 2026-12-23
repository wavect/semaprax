# Pattern and Literal Sugar v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

These spellings normalize in the parser to forms every later stage already
admits. Canonical text prints the explicit form.

| Written | Normalized to |
| --- | --- |
| `loop { body }` | `while true { body }` |
| `if let P = v { a } else { b }` | `match v { P => { a }, _ => { b }, }` |
| statement `match v { P => { a; }, Q => x += 1, R => (), }` | `match v { P => { a; 0 }, Q => { x = x + 1; 0 }, R => 0, };` |
| pattern `a..=b`, `a..b` | a fresh binding guarded by both bounds |
| `0xff`, `0o17`, `0b1010`, `1_000` | the decimal integer, with the same suffixes |

## Rules

- `loop` is a loop only before `{`. It has no value; `break` leaves it.
  A variable named `loop` keeps its other uses, such as `loop[2]`.
- A statement `if let` may omit `else` and its branch values; a branch value of
  any type is discarded. Where a value is required, every branch must end with
  one (`SPX-P203`); none is invented.
- `else if` and `else if let` mix in any order. An `if let` that ends a branch
  is the value of that branch.
- `break`, `continue` and `return` work inside a statement `if let`. The
  canonical form is then the statement `match v { … };`, which admits the same
  exits, also written by hand. An initializer or argument admits none
  (`SPX-T312`).
- A `match` that begins a statement may have arms without a value: a block
  that ends in a statement or is empty, one assignment (`x = v`, `x += v`,
  `p.f = v`, `v[i] = n`), or `()`. Such an arm yields `0`. In the same `match`
  an arm that does end with a value keeps an integer literal or an exit; any
  other value is discarded as `{ value; 0 }`. The `;` after the closing `}` is
  optional. Patterns, guards, exhaustiveness (`SPX-M101`, `SPX-T257`) and
  left-to-right evaluation are those of the value `match`, which is the
  canonical form. Such a `match` has no value: as the last item of a block
  that needs one, bound with `let`, or continued by an operator it keeps
  `SPX-P203`, and an assignment arm of a bound `match` keeps `SPX-P201`. Two
  shapes are refused with `SPX-P203` and a help that names the fix: a value
  arm written before a block arm whose last item is a statement `if`, a loop
  or another statement `match` when no arm ends in `;`, and a `match` on
  string literals, which is an `if` chain.
- An operator after a value `if let` continues it, as after a value `if`.
- `if let None = v` names the empty case unless the file declares its own `None`.
- `if let` and a plain `match` consume an owned `Option` or `Result` such as
  `Result<i64, string>`: they become `match own`, and a final `_` or `else`
  becomes the pattern of the case that is left. The file must declare the value:
  a call of one of its functions, a local bound to such a call or with a type,
  or an `own` parameter. A borrowed value, an imported call or a guarded arm is
  refused with one `SPX-O111` whose help writes the accepted `match`.
- Range bounds are integer literals of one type. An empty range, a mixed type,
  an open end or a `char` bound is refused with `SPX-P206`. An arm's own guard
  runs after both bounds hold. Ranges do not combine with `|`;
  the help asks for one arm per alternative.
- `_` separates two digits. Out-of-range values keep the codes of the decimal
  spelling. Floating-point literals do not group digits.
- `while let` is not admitted. Write
  `loop { if let Some(v) = next(x) { … } else { break; } }`.

The owning gates are `language::pattern_sugar`, `language::owned_match` and,
for the statement `match`, `language::statement_match`.
