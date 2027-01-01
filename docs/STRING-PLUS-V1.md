# String Plus v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence; Core Wasm evidence covers the `str` operands.

Audience: language users, agent authors, and compiler contributors.

`left + right` and `text += more` spell `string_concat(left, right)` and
`text = string_concat(text, more)`. Canonical text prints the call.

## When it applies

`+` never had a string meaning, so the parser rewrites it only when one operand
is certainly a `string` or a `str`:

- a string literal;
- a call to a compiler-owned function or a function of the same file whose
  declared result is `string`;
- a parameter or local in scope that is declared as `string` or `str`, or
  initialized with one of these;
- the item of `for name in names` over a `Vec<string>`, and `string_as_str(s)`.

A `char` beside a text is the text of that character: `s += c;` is
`s = string_concat(s, string_from_char(c));`. It was `SPX-T250`.

No previously accepted program changes meaning. A numeric or boolean literal
beside a string, every other arithmetic operator, and operands whose type the
source does not spell keep `SPX-T250`. Contracts also keep it, because joining
text allocates.

## Ownership

Both operands are consumed, exactly as by the call. Using a name after
`a + b` reports `SPX-O101`. `text += more` is the same-owner append of
[Owned String Loops v1](OWNED-STRING-LOOPS-V1.md), so it works in loops.
An assignment whose left text is also read by a later operand binds the
operands up to that one first, still from left to right, and canonical text
prints the bindings:

| Written | Normalized to |
| --- | --- |
| `s += s.to_string();` | `let _if1 = string_from_str(string_as_str(s)); s = string_concat(s, _if1);` |

`s += s;` is `s = string_concat(string_from_str(string_as_str(s)), s);` by the
rule of the next section.

## A name in braces outside a template

`"odd {n}"` is a text of seven characters. Only a template takes a value:
`f"odd {n}"`, which is `string_format("odd {n}")`, and the lines that print, `println("odd {n}")`.
Where a plain text holds `{name}`, `{name.field}` or `{name:spec}` and `name`
is a parameter or a local of the same function, `check` and `run` report the
warning `SPX-S115` with the template to write. The program stays valid and
prints the braces as before.

Nothing is reported for a template, for a text whose braces hold a quote or a
blank (`{"a": 1}`), for `{{name}}`, or for a name the function does not have.
A text that should keep such braces is written `string_format("{{n}}")`, which
is that text and ends the warning.

## A text that is given away and read again

A `string` has one owner. Where a name gives its text away and the same name
is read later, the parser passes a copy at the earlier use, and canonical text
prints it:

| Written | Normalized to |
| --- | --- |
| `greet(name)` and later `greet(name)` | `greet(string_from_str(string_as_str(name)))`, then `greet(name)` |
| `let tmp = a; a = b; b = tmp;` | `let tmp = string_from_str(string_as_str(a)); a = string_from_str(string_as_str(b)); b = tmp;` |
| `while … { out = out + sep; }` | `out = string_concat(out, string_from_str(string_as_str(sep)));` |

The rule is narrow on purpose:

- The name is bound once in its function and the source spells it as
  `string`: a `string` parameter, a `let` with that type, with a string
  literal, or with a call of a function of the file that returns `string`,
  with a sum of texts, with `string_from_str(…)` or with
  `string_format(…)`.
- The use gives the text away: the whole argument for a `string` parameter of
  a function of the file, an operand of `string_concat` (so of `+`), the value
  of `vec_push`, a record field (so a tuple element), a variant payload
  (`Some(name)`), a value of `string_format` (so a name in its template,
  `string_format("<{name}>")`), or the value of a `let` or of an assignment.
- The name is read later on some path, or a later statement replaces it.
  `println(name)` and `println("{name}")` are such reads: a line that prints
  copies its values itself. The last use gives the text itself. `text = text + "x";` gives and replaces in
  one statement and is left as written.
- A name bound to the text of another built-in (`let mut previous =
  string_from_i64(0);`) is copied for one case only: a later statement
  assigns the name before any read. The assignment releases the text it
  replaces, so the name must still own one; this was `SPX-O101` "String
  replacement starts with an unavailable owner". A later read of such a name
  keeps `SPX-O101`.
- The text field of a record counts as such a name, `p.name`, where `p` is
  bound once and the source spells its record: an `own` parameter, a `let`
  with that type or with a record literal. A later use of `p.name` or of `p`
  as a whole is the later read; a sibling field such as `p.n` is not.
  `take(p.name) + take(p.name)` and, in a loop, `println(c.name + ":" + t);`
  verify with the copy; they were `SPX-O109` and `SPX-T252`.
- In a loop, `while` and every `for` form alike, a use of a name bound
  outside the loop is followed by itself: each pass passes a copy.
  `return`, `break` and `continue` end what follows.
- Never for another type, in a closure, for a method or an imported function,
  or for a view such as `items[0]` or a field of a field: those keep `SPX-O101`,
  `SPX-T252` and their help.

`fmt` writes the copy as `greet(string_from_str(name))`, the short spelling
that is read back as the same program, and a second `fmt` leaves it.

Every program that gains a copy was refused before, so no accepted program
changes. `check --lint` reports each copy as `SPX-LINT022` and names
`borrow str` on the called function as the form without a copy.
Numbers need an explicit conversion such as `string_from_i64(n)`.

A `str` operand is only lent, so the parser copies it into the `string` that
the call consumes. The owned operand is never copied, and the owner of the view
keeps its loan rules.

## Views in the text functions

| Written, `t` is a `str` | Normalized to | Copies |
| --- | --- | --- |
| `t + "!"`, `s += t` | `string_concat(string_from_str(t), "!")`, `s = string_concat(s, string_from_str(t))` | the view |
| `string_slice(t, a, b)`, `string_find(t, x, from)`, `string_trim(t)`, `string_to_i64(t)`, `string_compare(t, x)`, `string_len_chars(t)` | the same call over `string_from_str(t)` | the view |
| `string_len(t)`, `string_is_empty(t)` | `str_len_bytes(t)`, `str_is_empty(t)` | nothing |
| `string_contains(t, x)`, `string_starts_with(t, x)` | the `str_*` function, as for [methods](METHOD-CALLS-V1.md#ownership) | nothing |
| `t == "a"`, `t != s`, `t < s` | `t == str"a"`, `t != string_as_str(s)`, `t < string_as_str(s)` for a named `string` | nothing |
| `t == p.name`, `p.name >= t` | `t == string_as_str(p.name)`, … for the `string` field of a named record, in a body | nothing |

```semaprax
module app.initials;

@id("app.main")
fn main() -> i64
{
    let names: Vec<string> = ["ann", "bob"];
    let mut initials = "";
    for name in names {
        if name != "bob" || string_len(initials) > 0 {
            initials += string_slice(name, 0, 1) + name;
        }
    }
    string_len(initials)
}
```

This returns `8`.

In a loop, a function that copies its first operand copies the whole view in
every pass. If the view is the same in every pass, the loop takes quadratic
time, and `check --lint` reports
[`SPX-LINT011`](LINT-V1.md#a-text-copied-in-every-pass). Write
`let text = string_from_str(t);` before the loop and use `text`. `+` copies only
the text it adds.

A result or copy used without a name, as in `string_len(string_trim(t))`, lives
until its pass or block ends. `continue`, `break` and `return` release it.

`string_byte_at(t, i)` stays refused, because `str_byte_at(t, index)` returns an
`Option<u8>`. `string_split` and `string_lines` are
[provided functions](TEXT-TOOLKIT-V1.md#split-and-lines) that take views; for a name such as
`string_join` the help names `join` of
[`std.text.ops`](STANDARD-LIBRARY-CATALOG.md). Contracts
admit only the forms that copy nothing.

## A view where a `string` is declared

In a function body a value that certainly is a `str` is copied where the file
declares a `string`:

| Written | Normalized to |
| --- | --- |
| `let w: string = words[0];`, `w = words[0];` | `let w: string = string_from_str(vec_str_at(words, 0usize));`, likewise |
| `Sale { item: w }`, `Note::Text { body: w }`, `Some(w)` of an `Option<string>`, `row with { item: w }` | the same constructor with `string_from_str(w)` |
| `take(w)` for a function of the file with `text: string` | `take(string_from_str(w))` |
| `w` or `return w;` in a function that returns `string` | `string_from_str(w)` |
| `list.push(w);` on a `Vec<string>` | the push of `string_from_str(w)` |
| `string_format("{}", w)` | `string_format("{}", string_from_str(w))` |
| `string_format("{}", if b { w } else { "x" })`, also a `match` | the copy in each branch that yields a `str` |
| `let v: Vec<string> = [w, "x"];`, `[Sale { item: w }]` | the list with `string_from_str(w)` |
| `shop.sign(w)` for a method of a class of the file, inherited ones included | `shop.sign(string_from_str(w))` |
| `tag<i64>(w, 3)`, `keep<string>(w)` for a generic function of the file | the call with `string_from_str(w)` where the parameter is a `string` for those type arguments |

- A `str` here is a `str"…"` literal, a name declared `str` or bound to one, the
  item of `for w in words`, `words[i]`, `string_as_str(s)`, a view from the host
  and `row.name` in `for borrow row in rows`. A literal becomes the `string`
  literal. The branches of an `if` or `match` in such a place count one by one.
- Every row was refused before, so no accepted program changes, and the printed
  form reads as itself.
- The copy hides no move. A `str` owns nothing, so nothing is taken from the
  owner of the view, and a view of a moved owner stays `SPX-O101`. A `string` is
  never copied: its second use stays `SPX-O101` too.
- `check --lint` reports a copy of one text that a loop repeats, as above. A
  parameter `text: borrow str` copies nothing.

In a loop that lends the rows of a record vector, `row.name` is a `str` like any
name: `println(row.name)`, `"- " + row.name`, `row.name == "tea"` and
`row.name.contains("e")` work.

A `let` without a type is a `string` where its value is an `if` or `match` whose
every value is certainly a text and at least one is a `str`:
`let c = if b { w } else { "x" };` is
`let c: string = if b { string_from_str(w) } else { "x" };`. A name cannot hold a
`str` that depends on a branch (`SPX-H006`, `SPX-T258`), so no accepted program
has that form.

Left as written, with a help that names the copy: an argument of an imported
function, of `super.method` and of a function value, such an `if` or `match`
where a value is a name that its own branch binds (`SPX-T211`, `SPX-T259`), and
every contract.

### The text of a borrowed record

Nothing can move out of a record that a parameter borrows, so `user.name` with
`user: borrow User` is copied where the file takes a `string`: every row of the
table above, both sides of `+`, and the result `{ user.name }`. The copy is
`{ let _v = string_as_str(user.name); string_from_str(_v) }`. It was `SPX-O108`,
or `SPX-O104` as a result. `let name: string = user.name;` was accepted before
and stopped a native build (`SPX-B104`); it has the same value and builds now.

The `string` field of any named record is lent where a function of the file takes
`text: borrow str`, as `size(string_as_str(user.name))`, and the methods of a
text read it in place. Taking the text of a record that the body owns still moves
it: a second use is `SPX-O109`.

## A text that a pattern binds

`println(e)` prints the text that `Ok(t)`, `Err(e)` or `Some(t)` binds from a
value the body owns, as `println("{e}")` does.

## A copy of a `string`

`string_from_str(s)` of a value that certainly is a `string` is its copy, so one
call copies both kinds of text. `s` keeps its text and can be moved later.

| Written | Normalized to |
| --- | --- |
| `string_from_str(s)` for a named `string`, such as the key in `for (k, v) in m` | `string_from_str(string_as_str(s))` |
| `string_from_str(sale.item)` for a `string` field of a named record | the same through a generated name for the view |
| `string_from_str("a")` | `string_from_str(str"a")` |
| `string_from_str(f(x))` for a call that returns a `string` | `f(x)`, which is new already |

Each was `SPX-T205` before. An argument whose type the file does not show stays
`SPX-T205`; the help says that the value is a `string` already.

## Views from the host

`arg_utf8`, `env_name_utf8` and `env_value_utf8` return a view that no name
owns, and a borrowed argument is read through a name. In a function body, a call
that receives one directly gets the name from the parser:

```text
string_from_str(env_value_utf8(0usize))
{
    let view = env_value_utf8(0usize);
    string_from_str(view)
}
```

This applies to every function and method that takes a `str`, and to
`str_as_bytes(view)` as the argument of another call. It needs the
operands before the view to be names, literals or `string_as_str(name)`, because
the lookup may fail and must not move in front of other work. Any other call
stays as written. In a function that also holds a view of a `string` it is then
refused with `SPX-H006` at the argument, and the help says to bind it with
`let`. A view of an unnamed owner, such as `string_as_str(string_trim(t))`, is
refused with `SPX-T266`, whose help also names the `let`.

## Case and float text

Two calls are spellings of a block over functions that every backend already
lowers, and the third is a function in source, so the interpreter, native C11 and the Core Wasm web package give the
same bytes. Canonical text prints the block and the
function.

| Written | Meaning |
| --- | --- |
| `string_to_upper(text)` | a new `string` with `a` to `z` as `A` to `Z` |
| `string_to_lower(text)` | a new `string` with `A` to `Z` as `a` to `z` |
| `string_from_f64(x)` | the shortest decimal text of an `f64` that reads back as the same value |

- The case calls change ASCII letters only. Every other scalar, `é` included,
  is copied. The argument is what `for ch in text` reads: a literal, a compiler
  text call, a call to a function of the file that returns `string`, or a name
  declared as `string` or `str`. It is read, not consumed. The block is a
  [text `for`](TEXT-FOR-V1.md) that appends
  `string_from_char(char_from_i64(…))` of each `i64_from_char(ch)`.
- `string_from_f64(x)` prints what Python's `repr` prints, `NaN` excepted: the
  fewest digits that no other `f64` is nearer to, with an exponent below `0.0001`
  and from `1e16` on. `2.0` is `2.0`, `7.5` is `7.5`, `0.1 + 0.2` is
  `0.30000000000000004`, `1.0e20` is `1e+20` and `0.00001` is `1e-05`.
  `{:.6}` prints six decimals, `7.500000`, which this call printed before 2026-12-25.
- It is `f64_shortest_text(x)`, a
  [provided function](TEXT-TOOLKIT-V1.md#split-and-lines): a file that prints an
  `f64` gets its source, `fmt` leaves it out again, and a Project keeps it in
  each module that prints an `f64`. The argument is an `f64` whose type the source
  spells, as for a [cast](CASTS-V1.md); `x.to_string()` is the same call.
  `scripts/check_f64_text.py` compares the function with `repr` on random bit
  patterns, a million by default.
- A field with decimals is `f64_fixed_text(x, 100.0)`; its second argument is the
  power of ten of the decimals.
- Every `f64` has a text. With decimals a finite value prints all digits before
  the point, so `1.0e20` with `{:.2}` is `100000000000000000000.00` and the largest
  `f64` has 309 of them. NaN is `NaN` and the infinities are `inf` and `-inf`,
  without decimals. No value fails.
- The text with decimals is the decimal number nearest to the exact value of the
  `f64`, and of two that are as near the one whose last digit is even.
  [`f64_round_to`](NUMERIC-FUNCTIONS-V1.md) has the same rule, in the same
  function `f64_scaled_round`. A negative value that
  rounds to zero prints `-0.00`, and `-0.0` is `-0.0` or `-0.00`, as in C and Python.
  From 2^53 on an `f64` has no fraction, and every decimal is `0`.
- An `f64` value of `string_format` is printed the same way:
  `string_format("mean={}", mean)` is
  `string_format("mean={}", string_from_f64(mean))`.
- The value may be a field of a record, also of a nested one, of a call or of a
  branch: `string_format("{} {:.2}", answer.rcond, solve(a).spread.low)`. It is
  evaluated once, in its place, and only the field is read. In a Project
  `semaprax fmt .` also reads the records and the results of imported functions.
  Run `fmt` before `check` to expand these project spellings. With imported
  type information, a precision on a known non-f64 scalar produces
  `SPX-T204` during formatting, before writing the offending file.
- Limits: the function returns a scalar or a record without type arguments, and
  the file imports that record with `use type`. A field behind an imported
  `Option`, `Result` or generic result, a method result, and a name bound inside
  a block that is itself the value still need `let x: f64 = …;`.
- A `char` value of `string_format` whose type the source spells is
  `string_from_char(c)`.
- A field of a `string_format` template in a function body may have a precision
  and a width. The parser replaces the field with `{}` and the value with the
  call or the block that prints it, so every engine prints the same bytes and
  canonical text shows `{}`; `fmt` keeps the field:

  | Field | Meaning |
  | --- | --- |
  | `{:.2}` | an `f64` with 0 to 17 decimals; `{:.0}` has no point |
  | `{:>8}`, `{:<8}` | spaces in front of the text or behind it, up to 1 to 64 characters |
  | `{:^8}` | spaces on both sides; an odd one stands behind the text |
  | `{:-^30}`, `{:.<20}`, `{:0>5}` | an ASCII character in front of `^`, `<` or `>` fills instead of the space, except a bracket, a quote, `,` and `\` |
  | `{:08}` | zeros between the sign and the digits of a number whose type the source spells |
  | `{:>8.2}`, `{:<8.2}`, `{:08.2}` | both |

  A longer text stays whole, and a width applies to `NaN` and `inf` as to digits.
  A tie goes to the even digit, as in Python, C, Rust and Go, so `2.5` with `{:.0}` is `2`,
  `3.5` is `4` and `0.125` with `{:.2}` is `0.12`. Only an exact tie does:
  `2.675` is `2.67`, `0.615` is `0.61` and `1.005` is `1.00`, because the `f64`
  that each of them names is a little smaller. A negative value keeps
  its sign: `-0.004` with `{:.2}` is `-0.00`. A precision on a value of another type is refused. Every other field,
  such as `{:?}`, `{0}` or `{:8}`, is `SPX-T204`, whose help lists these.
- A field may [hold its value](PRINTLN-V1.md): `string_format("{n} {x:.2}")` is
  `string_format("{} {:.2}", n, x)`. A `string` name is consumed as behind the
  template; the calls that print copy it.
- A file that introduces one of the names keeps its meaning. A call whose
  argument type the source does not spell keeps `SPX-T203`, and the help names
  the typed binding.

The owning gates are `language::string_plus`, `language::text_views`,
`language::text_exits`, `language::printing_web::everyday`,
`language::printing_web::float_texts`, `language::printing_web::text_copies` and
`project::program_main`.
