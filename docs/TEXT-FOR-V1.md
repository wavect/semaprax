# Text For v1

Status: implemented parse-level spelling with focused local source, graph, interpreter, native C11 and Core Wasm evidence.

Audience: language users, agent authors, and compiler contributors.

`for ch in text { body }` runs `body` once for each Unicode scalar of `text`,
in order, with `ch` bound to that `char`.

```semaprax
module app.vowels;

@id("app.vowels")
fn vowels(text: borrow str) -> i64
{
    let mut count = 0;
    for ch in text {
        if ch == 'a' || ch == 'e' || ch == 'i' || ch == 'o' || ch == 'u' {
            count += 1;
        }
    }
    count
}

@id("app.main")
fn main() -> i64
{
    let word = "banana";
    vowels(string_as_str(word))
}
```

This returns `3`. A scalar is a code point, not a grapheme: a letter followed
by a combining accent is two iterations.

## When it applies

The parser recognizes text from what the source spells:

- a parameter or local in scope that is declared as `string` or `borrow str`;
- a string literal or `str"…"` literal;
- a call to a compiler-owned function or a function of the same file whose
  declared result is `string`, and `string_as_str(name)` or
  `vec_str_at(names, i)`;
- a local initialized with one of these.

Any other operand, such as a record field, keeps `SPX-T284`; bind it to a
`string` or view name first. `for borrow` and `for own` are unchanged.

## Meaning

For an owned name the loop is

```text
if true {
    let _if1 = string_as_str(text);
    let _if2 = usize_from_i64(str_len_bytes(_if1));
    let mut _if3 = 0usize;
    while _if3 < _if2 {
        let ch = str_char_at(_if1, _if3);
        _if3 = _if3 + if ch < '\u{80}' { 1usize } else if ch < '\u{800}' { 2usize }
            else if ch < '\u{10000}' { 3usize } else { 4usize };
        body
    }
}
```

A name that already is a `borrow str` needs neither the view nor the scope. A
literal or call is bound to a name first and released after the loop. Canonical
text keeps `for ch in text`, but prints these ordinary statements when a program
transformation changed any generated part.

- The text is borrowed, not consumed. It can be read, moved, appended to or
  replaced after the loop.
- The view is a shared loan while the loop runs, so the body cannot change or
  move the text (`SPX-H006`, or `SPX-T252` for a move). Owning reads such as
  `string_len(text)` overlap the same loan; compute them before the loop.
- `break`, `continue` and `return` work. The offset advances before the body.
- The body has the profile and refusals of a [`while` body](WHILE-LOOPS-V1.md).
- Each iteration decodes at most four bytes, so work is linear in the text. The
  interpreter spends fewer than 32 steps per scalar around a trivial body:
  1 KiB of ASCII stays under 32,768 of the default 1,000,000 steps.

## `str_char_at`

`str_char_at(value: borrow str, offset: usize) -> char`, identity
`core.str.char-at`, returns the scalar that starts at byte `offset`. An offset
at or past the end, or inside a scalar, selects the checked status
`semaprax.convert.v1` code 1 (class `adapter`, not retryable) on every backend.
It allocates nothing. The name is reserved (`SPX-S113`); arity, operand types
and type arguments report `SPX-T204`, `SPX-T205` and `SPX-T225`.

| Backend | Lowering |
| --- | --- |
| Interpreter | Decodes the bytes at the offset of the immutable view |
| Native C11 | A private helper, emitted only when called, that checks the bounds and the encoding of the one scalar it reads |
| Core Wasm | One to four calls of the existing `spx_bytes_get` import; failure uses wire status 21 |

The aggregate lane and the explicit `text-toolkit-v1` profile lower it. The
`text-toolkit-v1` profile also admits `str_len_bytes`. Scalar public text
exports refuse `str_char_at` with `SPX-W119`, as they do `str_byte_at`.

The owning gate is `language::text_for`.
