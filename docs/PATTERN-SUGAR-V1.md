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
| `match v { P => Ok(a), _ => Err("no"), }` where `Result<i64, string>` is declared | a selecting `match` and a plain `if` that builds the value |
| `Red` for a case without payload of a variant of the file | `Light::Red {}` |
| `variant Token { Number(i64), Span(i64, i64) }` | `Number { value: i64 }`, `Span { first: i64, second: i64 }` |
| `Token::Number(3)`, `Token::Span(a, _) => …` | `Token::Number { value: 3 }`, `Token::Span { first: a, second: _part1 } => …` |
| `Token::Symbol('+' \| '-') => …` | `Token::Symbol { value: _part1 } if (_part1 == '+' \|\| _part1 == '-') => …` |
| pattern `a..=b`, `a..b` | a fresh binding guarded by both bounds |
| `0xff`, `0o17`, `0b1010`, `1_000` | the decimal integer, with the same suffixes |

## A pattern inside a pattern

```text
match withdraw(acc, 30) {
    Ok(a) => a,
    Err(Bank::NoFunds { need: 1 }) => 0,
    Err(Bank::NoFunds { need }) => need,
    Err(Bank::NoAccount) => 9,
}
if let Some((a, b)) = pair(n) { … }    match pair(n) { Some((a, b)) => { … } _ => {} }
```

- The value is read once and so is each part that a row looks at, under a name
  with its type; the rows are then a chain of `if`, as for `match (a, b)`
  (`TUPLES-V1.md`). Each body stands once and the last row needs no test.
- Inside a case, a tuple or a record stand literals, several with `|`, ranges,
  names, `_`, and cases, tuples and records again.
- A missing combination is named, `Err(Bank::NoAccount)`, and so is a row that is
  never reached (`SPX-P206`). A row with `if` or a range does not count.
- A part is a scalar, the text of an `Option` or a `Result`, or a variant, tuple or
  record of scalars.
- Where a case holds anything else, such as a record with a `string`, or a guard
  tests a text, the rows become one arm for each case: the arm takes what the case
  holds, and the rows of the case are the chain over that. A row for several cases
  stands in the arm of each, where it is short.
- An `if let` with `&&`, and types of other files keep their refusal.

## A variant that holds a text

```text
match next(n) { Msg::Text { s } => println(s), _ => println("other") }
let word = match m { Msg::Text { s } if s == "stop" => "end", Msg::Text { s } => s, _ => "none" };
```

- The `match` becomes `match own` or, on a parameter that it only reads, `match
  borrow`; `_` becomes the cases that are left. What an arm yields is discarded in
  a statement; elsewhere it is assigned to a `let mut` before the `match`, where the
  arms certainly yield one scalar type or `string`.
- An arm that takes a borrowed text copies it.

## Rules

- `match light { Red => 3, Green => 2, }` names cases where the source shows that
  the matched value has the type of that variant: a parameter, a typed or
  constructed local, or a call. A match on any other value keeps `Red` as the
  name of the whole value. As a value, `Red` is the case where nothing in scope
  and no function has the name and one variant of the file has the case
  (`SPX-T202` otherwise). Cases with a payload keep `Shape::Circle { r: 1 }`.
- A case of a variant of the file may list one to four types without names. One
  value is the field `value`, more are `first`, `second`, `third` and `fourth`,
  as in a [tuple](TUPLES-V1.md). A case with an `@id` gives each field its own,
  such as `lexer.token.number.value`. `Token::Number(x)` builds the case and is
  its pattern; a part of a pattern is a name, `_`, or integer, `char` or `bool`
  literals between `|`. A literal is a condition of the arm in front of the
  arm's own, so the rules of guards hold: every payload is a `Copy` scalar, and
  an arm without a condition covers the case (`SPX-T254`, `SPX-M101`). A case
  with named fields is not built by position, and a list with another number of
  values stays refused. Both were `SPX-P106` before.
- `0 <= r < 4` is `SPX-P106`, and the help writes `0 <= r && r < 4`. It was
  `SPX-T208`. `a < b == on` and `(a < b) == on` keep their one meaning.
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
- A `match` whose arms all end with a value is a statement too when another
  item of the block follows its `}`:
  `match o { Some(n) => show(n), None => show(0), }` and then `total`. It is
  that `match` followed by `;`: the arms are unchanged and agree on a type as
  before. A name, a keyword other than `as` and `with`, or a literal must
  follow; before an operator or the end of the block it stays a value.
- The last arm may leave out its `,`, and so may an arm that is a block:
  `Some(n) => { total += n; }` and the next arm on the next line. The
  canonical text has the `,`, and every other arm needs it (`SPX-P106`).
- A `match` that begins a statement may have arms without a value: a block
  that ends in a statement or is empty, one assignment (`x = v`, `x += v`,
  `p.f = v`, `v[i] = n`), `()`, a statement `if`, or a `match` that has such an
  arm itself. Such an arm yields `0`. In the same `match`
  an arm that does end with a value keeps an integer literal or an exit; any
  other value is discarded as `{ value; 0 }`. The `;` after the closing `}` is
  optional. Patterns, guards, exhaustiveness (`SPX-M101`, `SPX-T257`) and
  left-to-right evaluation are those of the value `match`, which is the
  canonical form. Such a `match` has no value: as the last item of a block
  that needs one, bound with `let`, or continued by an operator it keeps
  `SPX-P203`, and an assignment arm of a bound `match` keeps `SPX-P201`. A
  `match` on string literals with such arms is the discarded `if` chain.
- A by-value `match` or `if let` may build `Option<string>` or a `Result`
  that carries `string` where a function result or `let name: T` declares the
  type and every arm ends in `Some`, `None`, `Ok` or `Err`, also after
  statements in a block arm. It becomes
  `let _if1 = v; let _if2 = match _if1 { P => 0, _ => 1, };` and
  `if _if2 == 0 { Ok(match _if1 { P => a, _ => 0, }) } else { Err("no") }`:
  the scrutinee and each guard run once, only the selected payload is
  evaluated, and a named scrutinee is read in place. The other payload types
  are `i64`, `bool`, `usize` and `u8`. An arm that ends in anything else, such
  as a nested `if`, keeps `SPX-T258`. `match own` and `match borrow` are
  untouched.
- A by-value `match` on an `Option` of a scalar may also end in any owned value,
  `return` included, and so may `let Some(n) = v else { return Err("no"); };` in
  a function that returns a `Result`, an `Option`, a `Vec` or a `Map` that owns
  data. It becomes `let _if1 = v; let _if2 = match _if1 { Some(n) => 0, None => 1, };`
  and `if _if2 == 0 { let n: i64 = match _if1 { Some(n) => n, None => 0, }; … }
  else { return Err("no"); }`. The source has to show the scalar: `string_to_i64`,
  `string_to_f64`, a function of the file, or a name with a type. It was `SPX-T258`.
  A `match` on a `Result` of two scalars is the same where the function returns an
  `Option` or a `Result` that owns data, and `let Ok(n) = v else { … };` with it.
- `f(n)?` that yields a scalar in such a function is that `match`:
  `let v = f(n)?; Ok(string_from_i64(v))` is
  `match f(n) { Ok(v) => Ok(string_from_i64(v)), Err(e) => Err(e), }`. `f` is a
  function of the file whose error is the scalar error of the function around it.
  The `?` may stand in an operand, an argument, a condition, a block or a branch
  that ends the function; an owned value may be live, and it is released on both
  paths. It moves in front of its statement only past names, literals and
  comparisons, so evaluation keeps its order: `1 / d + f(n)?` stays `SPX-H006`,
  whose help names the arms. In a loop or a statement `if`, `let v = f(n)?;`,
  `v = f(n)?;`, `v += f(n)?;` and `f(n)?;` leave by `return Err(e);`; an operand there
  stays `SPX-T252` or `SPX-T218`. `f32` payloads stay refused. Each `?` nests the rest of its
  block, so long chains are refused.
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
- `while let pattern = value { … }` is
  `loop { if let pattern = value { … } else { break; } }`, which is also its
  canonical text. The value is read again before each round. A value that starts
  with `if` or `match` is refused; bind it first.
- `let Some(n) = value else { … };` is `let n = match value { Some(n) => n, None => { … }, };`,
  and `let Ok(n) = value else { … };` the same with `Err(_)`. The rest of the block
  then runs in the arm that goes on, which is the canonical text. The last
  statement of the block after `else` is `return`, `break` or `continue`; any other
  block, a pattern with more than one name and a value that starts with `if` or
  `match` are refused with `SPX-P106` and the form to write.

The owning gates are `language::pattern_sugar`, `language::owned_match` and,
for the statement `match`, `language::statement_match`.
