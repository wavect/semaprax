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

`s += s;` stays `SPX-O101`: it needs a copy, so write `s += s.to_string();`. The help
names the copy as the function call, `string_from_str(string_as_str(s))`.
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
| `t == "a"`, `t != s` | `t == str"a"`, `t != string_as_str(s)` for a named `string` | nothing |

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
`Option<u8>`. There is no `string_split`; the help names `split` of
[`std.text.ops`](STANDARD-LIBRARY-CATALOG.md), which takes two views. Contracts
admit only the forms that copy nothing.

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

The owning gates are `language::string_plus`, `language::text_views` and
`language::text_exits`.
