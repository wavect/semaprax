# Pattern and Literal Sugar v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

These spellings normalize in the parser to forms every later stage already
admits. Canonical text prints the explicit form.

| Written | Normalized to |
| --- | --- |
| `loop { body }` | `while true { body }` |
| `if let P = v { a } else { b }` | `match v { P => { a }, _ => { b }, }` |
| pattern `a..=b`, `a..b` | a fresh binding guarded by both bounds |
| `0xff`, `0o17`, `0b1010`, `1_000` | the decimal integer, with the same suffixes |

## Rules

- `loop` is a loop only before `{`. It has no value; `break` leaves it.
- A statement `if let` may omit `else` and its branch values. Where a value is
  required, every branch must end with one (`SPX-P203`); none is invented.
- An operator after a value `if let` continues it, as after a value `if`.
- `if let None = v` names the empty case unless the file declares its own `None`.
- Range bounds are integer literals of one type. An empty range, a mixed type,
  an open end or a `char` bound is refused with `SPX-P206`. An arm's own guard
  runs after both bounds hold. Ranges do not combine with `|`.
- `_` separates two digits. Out-of-range values keep the codes of the decimal
  spelling. Floating-point literals do not group digits.
- `while let` is not admitted.

The owning gate is `language::pattern_sugar`.
