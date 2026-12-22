# String Plus v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

`left + right` and `text += more` spell `string_concat(left, right)` and
`text = string_concat(text, more)`. Canonical text prints the call.

## When it applies

`+` never had a string meaning, so the parser rewrites it only when one operand
is certainly a `string`:

- a string literal;
- a call to a compiler-owned function or a function of the same file whose
  declared result is `string`;
- a parameter or local in scope that is declared as `string` or initialized
  with one of these.

No previously accepted program changes meaning. A numeric or boolean literal
beside a string, every other arithmetic operator, and operands whose type the
source does not spell keep `SPX-T250`. Contracts also keep it, because joining
text allocates.

## Ownership

Both operands are consumed, exactly as by the call. Using a name after
`a + b` reports `SPX-O101`. `text += more` is the same-owner append of
[Owned String Loops v1](OWNED-STRING-LOOPS-V1.md), so it works in loops.
Numbers need an explicit conversion such as `string_from_i64(n)`.

The owning gate is `language::string_plus`.
