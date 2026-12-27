# Format Writer v1

Status: implemented additive source profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).

Audience: standard-library contributors, compiler maintainers, and backend
implementers.

`std.format` provides allocation-free, type-directed rendering into the
caller-owned `std.io.Writer`. It has no runtime format-string parser and does
not add a public export or a nominal ABI.

## API surface

The package exposes these source functions through an exact bundled dependency:

```text
std.format.append_str(value: borrow str, output: own std.io.Writer)
    -> std.io.Writer
std.format.append_i64(value: i64, output: own std.io.Writer)
    -> std.io.Writer
std.format.append_usize(value: usize, output: own std.io.Writer)
    -> std.io.Writer
std.format.append_bool(value: bool, output: own std.io.Writer)
    -> std.io.Writer
```

Each function takes ownership of the Writer, appends the exact byte
representation at its current position, and returns it. `append_str` copies
borrowed UTF-8 bytes. Integers use decimal ASCII without leading zeroes;
negative `i64` values, including the minimum, start with `-`. Booleans render
as `true` or `false`.

The helper functions `byte`, `digit_byte`, `usize_len`, `usize_byte`,
`i64_len`, and `i64_byte` provide the checked length and indexed-byte policy
used by the append operations. Their contracts reject out-of-range byte or
digit requests and out-of-range indexes before a write.

## HTML element text

```text
std.format.html_text_len(value: borrow str) -> usize
std.format.append_html_text(value: borrow str, output: own std.io.Writer)
    -> std.io.Writer
```

Use these helpers for plain text between ordinary HTML tags, such as a
label inside a paragraph. The caller supplies the tags separately. The
writer emits the following entities and copies every other UTF-8 byte.

| Input | Output |
| --- | --- |
| `&` | `&amp;` |
| `<` | `&lt;` |
| `>` | `&gt;` |
| `"` | `&quot;` |
| `'` | `&#39;` |

An input of `&amp;` therefore writes `&amp;amp;` once. The result is ordinary
bytes with no safety type. This operation does not sanitize markup. It is
unsuitable for attributes, URLs, scripts, styles or other embedded languages.

Both functions require at most 3,074,457,345,618,258,602 input bytes,
the largest `usize` divided by six and rounded down. Six is the longest
replacement, so the exact length and all intermediate sums fit. The writer
checks its cursor before subtracting it from capacity, then checks the
entire expanded length against the remainder. It writes from a fixed
24-byte table without constructing an escaped string. See the [label
example](../std/format/src/examples.spx).

The HTML addition has separate [focused controls](../tests/project/standard_library/formatting.rs).
`format_writer_html_text_executes_on_all_three_backends` selects
[`test_html_text`](../std/format/src/tests.spx) for the interpreter, native
C11 and Core Wasm. `format_writer_html_text_preflights_expansion_and_cursor`
checks interpreter contract refusal for a one-byte short buffer and a forged
position. The release evidence below predates these additions.

## Field padding

Aligned output is the additive half of the same profile:

```text
std.format.pad_len(content: usize, width: usize) -> usize
std.format.append_fill(fill: u8, count: usize, output: own std.io.Writer)
    -> std.io.Writer
std.format.append_str_left(value: borrow str, width: usize, fill: u8,
    output: own std.io.Writer) -> std.io.Writer
std.format.append_usize_right(value: usize, width: usize, fill: u8,
    output: own std.io.Writer) -> std.io.Writer
```

`pad_len` is the larger of content length and requested width. A field is
therefore never narrower than its content. Longer content is written in full,
**never truncated**, and the returned cursor reflects all bytes written. `append_str_left` writes the content and then fill bytes;
`append_usize_right` writes fill bytes and then the decimal digits.
`append_fill` is the shared primitive and is useful alone for separators and
indentation, with a `count` of zero writing nothing and leaving the cursor
untouched.

Each padded operation preflights `pad_len` — the whole field, not just the
content — against the writer's remaining capacity, so a buffer that could hold
the content but not its padding fails before any byte is written. The fill byte
is an ordinary `u8`; the profile applies no character, Unicode or locale
policy, and a fill byte that is not printable is written as given. Alignment is
byte alignment: for non-ASCII text the field counts UTF-8 bytes, not display
columns.

General format strings, arbitrary alignment modes, grouping separators, and
floating-point rendering remain Missing.

## Writer contract and evaluation

Every append operation preflights the Writer position and exact remaining
capacity before its first `bytes_set`. A rejected call therefore leaves no
partial output or published replacement Writer. A successful call advances the
cursor by exactly the emitted byte count and preserves the caller's unwritten
suffix. Arguments and helper calls evaluate left to right, and ownership is
transferred at the ordinary consuming-call boundary.

The implementation uses the existing `std.io` Writer and byte operations. It
does not allocate, grow a buffer, perform effects, or acquire filesystem,
process, network, home, secret, key, wallet, or signing authority. The package
uses the private `useful-data.v2` profile and the bundled `std.io` dependency;
its export list is empty. Internal borrowed `str` and ordinary owned byte
record signatures are admitted by the compiler, while public export rules and
the public ABI remain unchanged.

## Scope and verification

This slice covers strings, `i64`, `usize`, and `bool` appended into a supplied
Writer. It does not supply general format strings, floating-point rendering,
allocation, or production support.

The historical local verification passed seven owned-function-import unit
tests, including positive borrowed-`str` and ordinary owned-byte-record imports
and refusal of a non-byte record. Eight individually runnable named SPX tests
passed on the interpreter, native C11 at `-O0` and `-O2`, and repeated Core Wasm
with a strict two-entry byte arena; the pure helper case uses zero allocation.
Five short-output and forged-output preflight cases passed twice with exact
`requires`-false status through the bundled `std.format` consumer and its
transitive `std.io` dependency. Metadata and catalog regeneration also passed.

The named tests run individually because the per-function static allocation
limit is unchanged. The implemented release corpus has hosted-green evidence;
the historical case counts retain their original local scope. General format
strings, floating-point rendering and production support remain outside this
bounded profile.
