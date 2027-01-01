# Text Toolkit v1

Audience: language users, agent authors, and compiler contributors.

Status: Partial — implemented for the reference interpreter and generated C11
(`run`, `run --native`, `build --target native`). On Core Wasm, the
[`text-toolkit-v1` web profile](WASM-TEXT-TOOLKIT-V1.md) runs it. It builds on
[Owned String Loops v1](OWNED-STRING-LOOPS-V1.md) and the
[string operations](STRING-OPS-V1.md).

## Objective

An ordinary command-line program reads a file named by an argument, cuts its
text into lines and fields, parses numbers, counts, and prints a report. Before
v1 a single `.spx` file could do none of that: `semaprax run` passed no program
arguments, nothing turned file contents into a `string`, and nothing cut a
`string` into pieces. v1 adds five pure text operations, one file operation,
and a command-line profile for single-file programs.

For a native command, use `semaprax build app.spx --target native --output app`
with a fresh destination. Omit `--profile`: the explicit `text-toolkit-v1`
CLI selection belongs to Wasm/web exports, and native text support follows the
source program. Existing outputs are refused (`SPX-I307`); select a new output
or explicitly remove your previous build artifact before rebuilding.

## Operations

All six are compiler-owned and reserved like the other `string_*` names
(declaring one is `SPX-S113`). They resolve to ordinary monomorphic calls with
the stable identities below; no prelude bytes, graph schema version, or
earlier program's projection changes.

| Function | Stable identity | Signature |
| --- | --- | --- |
| `string_slice` | `core.string.slice` | `(s: string, start: i64, end: i64) -> string` |
| `string_find` | `core.string.find` | `(s: string, needle: string, from: i64) -> i64` |
| `string_to_i64` | `core.string.to_i64` | `(s: string) -> Option<i64>` |
| `string_trim` | `core.string.trim` | `(s: string) -> string` |
| `string_byte_at` | `core.string.byte_at` | `(s: string, index: i64) -> i64` |
| `file_read_text` | `core.host.file-read-text` | `(path: borrow str) -> string`, effect `fs.read` |
| `file_status` | `core.host.file-status` | `(path: borrow str) -> i64`, effect `fs.read`; see [`file_status`](#file_status) |

Offsets and indexes are **byte** offsets into the UTF-8 encoding.

- `string_slice` copies bytes `[start, end)`. It fails with
  `semaprax.text.v1` code 1 unless `0 <= start <= end <= string_len(s)`, and
  with code 2 when `start` or `end` splits a multi-byte character.
- `string_find` returns the offset of the first occurrence of `needle` at or
  after `from`, or `-1`. An empty needle matches at `from`. `from` outside
  `0..=string_len(s)` fails with code 1.
- `string_to_i64` accepts an optional leading `-` followed by one or more
  ASCII digits and nothing else (leading zeros are allowed, `-0` is `0`). Any
  other text, including `+5`, spaces, and values outside the `i64` range, is
  `Option::None {}`. It never fails.
- `string_trim` removes leading and trailing ASCII whitespace: space, tab,
  line feed, vertical tab, form feed, and carriage return.
- `string_byte_at` returns the byte at `index` as `0..=255`; `index` outside
  `0..string_len(s)` fails with code 1. It classifies characters without
  allocating.
- `file_read_text` reads one whole file, at most 1 MiB, and returns it
  as a `string`. Bytes that are not valid UTF-8 fail with code 3. File
  failures select the existing [Filesystem I/O v1](FILESYSTEM-IO-V1.md)
  statuses: `semaprax.filesystem.v1` code 1 (invalid path), 2 (not found), 4
  (over 1,048,576 bytes, or over 64 file operations in one run), 5 (I/O
  failure), 6 (authority denied), 7 (not a regular file). The path grammar and
  the operation count are those of `file_read`. A text read reserves no part of
  the 1 MiB that the `file_read` and write operations of one run share. A
  command built for a
  [selected file](INVOCATION-SELECTED-FILE-INPUT-V1.md) keeps its bound of
  65,536 bytes.

### Split and lines

`string_split(text, separator) -> Vec<string>` and
`string_lines(text) -> Vec<string>`, also written `text.split(separator)` and
`text.lines()`, are functions the compiler provides as source. A file that
calls one and does not declare or import that name is read as if the function
stood at its end:

```text
let fields = string_split(line, ",");
for field in fields { total = total + string_len(field); }
let rows = text.lines();
```

- `string_split` gives every field in order. Two neighbouring separators hold
  an empty field, and so do the ends: `",x,"` has three fields and `""` has
  one. The separator is any text of one byte or more.
- `string_lines` gives every line without its `\n` or `\r\n`. A final line
  needs no terminator and a terminator at the end opens no further line:
  `"a\nb\n"` has two lines and `""` has none. A `\r` at the end of the text is
  left out as before a `\n`; any other `\r` stays in its line.
- Both take `borrow str` values. A `string` name or literal is lent, so the
  call consumes nothing.

The functions are ordinary source over `string_find`, `string_slice` and
`vec_push<string>`, with the identities `<module>.string_split` and
`<module>.string_lines`. Every engine therefore runs them as it runs the
file's own functions: the interpreter, native C11 and the default web package
(`build --target web`) run every one. The narrower
[`text-toolkit-v1` web profile](WASM-TEXT-TOOLKIT-V1.md) has no vectors, so it
refuses `string_split`, `string_lines` and `string_join` with `SPX-W111`, and
it takes no `str` literal as an argument: there, write
`let fill = "0";` and pass `fill`. Their limits and failures are those of the
operations they use:

| Case | Outcome |
| --- | --- |
| empty separator | `semaprax.contract.v1` code 1, the `requires` of `string_split` |
| more than 1,048,576 fields or lines | `semaprax.vec.v1` code 3, as `vec_with_capacity<string>` |
| text over the [longest text](#longest-text) | the status of the copy the function makes |

Each call copies the text once and reads it twice, so the work grows with the
length of the text and the number of fields.

`fmt` keeps the call and leaves the provided function out, so a formatted
file stays as short as the one that was written: `text.split(",")` is printed
as `string_split(text, ",")` and the parser brings the function in again. The
rule is one check: a provided function is left out when the shorter text, read
again, is the same program. So these stay in the file as the file's own:

- a function with one of these names that the author wrote or changed,
- one that the rest of the file does not call, and one with a comment inside.

An unchanged one is left out wherever it stands, and the program then has it
behind the file's own functions, where the parser adds it.

`fmt --check` asks for the short text. The graph, the revision and `check` are
those of the program with its functions, whichever text the file holds. A
[semantic patch](SEMANTIC-PATCH-V2.md) writes the whole program, so after
`semaprax patch` the functions stand in the file in the patch's explicit
spelling and stay there; a patch that renames a provided function is refused
while the file leaves it out. A Project admits only the text with the functions
(`SPX-G170`), so `semaprax fmt <dir>` writes them into its sources, and a
project transaction writes the same text. `fmt` of one file and the language
server's format decide the same way: a file that the nearest `semaprax.toml`
above it lists as a source gets the text with the functions, any other file
the short text.

For a standalone file that should keep the full definitions, use
[`semaprax fmt --explicit <file.spx>`](CANONICAL-COMMENTS-V1.md#explicit-source-formatting).
Add `--check` to verify that spelling after a semantic patch. Ordinary
`fmt --check` still expects the shorter spelling when it can omit a function.

With its functions the text of `string_split` is about 860 bytes and that of
`string_lines` about 830, plus the module name in each identity (measured for
module `app.t`; no tokenizer was at hand for a token count). That is the cost
of a function an author keeps in the file.

The function spelling brings its function in wherever the file calls the name
and neither declares nor imports it. The method spelling does so only where
the source spells the receiver as text: a `string` or `str` name, a literal, or
a call the parser already types, the rule of `v.len()` in
[Method Calls v1](METHOD-CALLS-V1.md). A method `split` or `lines` of a class,
or of a value whose type the parser does not read, is left alone, and the
verifier names `string_split(text, sep)` where the receiver turns out to be
text. A file that declares its own `string_split` or `string_lines` keeps its
meaning, and `text.split(x)` then calls that function.

The file's meaning holds for the file's own calls only. A provided function that
is offered to programs is never called by another one, so a file may declare its
name freely: `vec_variance_f64` does not use a `vec_mean_f64` of the file. What
provided functions share are helpers such as `f64_exp_sum`. A file that declares a
helper with another text and also calls a provided function that needs it is
refused with `SPX-S113` at its declaration, and the help proposes another name.
Without such a call the name is free.

The names inside a provided function are its own. A function of the file may
have the name of one of its locals: `string_to_f64` holds a local `first`, and
`first("ab").unwrap_or(-1)` of a file with `fn first(…) -> Option<i64>` and a
call of `string_to_f64` keeps its meaning. It was `SPX-T203` "method
`unwrap_or` on generic class `Option` is not supported in this slice".

Every part of a provided function has the place of
the call that brought it in, the first one in the file. A failure inside it,
such as the empty separator, is reported at that call.

### More provided functions

These are provided by the same rule as [split and lines](#split-and-lines): a
file gets the source of the ones it calls, `fmt` leaves it out again, and a
failure inside one is reported at the call. Every text parameter is a
`borrow str`, so a `string` name or a literal is lent.

| Function | Result | Canonical bytes |
| --- | --- | --- |
| `string_join(parts: borrow Vec<string>, separator)` | the parts with `separator` between neighbours; no parts give `""` | 375 |
| `string_ends_with(text, suffix)` | whether the last bytes of `text` are `suffix`; `""` ends every text | 300 |
| `string_repeat(text, count)` | `text` `count` times | 308 |
| `string_to_f64(text)` | the `Option<f64>` a decimal number spells | 2,465, and 5,744 for `f64_near_decimal`, `f64_text_rounds_up` and `f64_long_product` |
| `string_to_i64_radix(text, radix: i64)` | the `Option<i64>` that digits of a radix from 2 to 36 spell | 950 |
| `string_trim_chars(text, set)` | `text` without the characters of `set` at both ends | 504 |
| `string_trim_start(text, set)`, `string_trim_end(text, set)` | the same at one end | 463, 415 |
| `string_chars(text)` | every Unicode scalar as a `Vec<char>` | 268 |
| `vec_reverse<T>(values: own Vec<T>)`, `vec_reverse_string(values: own Vec<string>)` | the elements in the other order; `T` is a Copy scalar | 477, 354 |
| `vec_index_of_i64(values, wanted)`, also `_f64`, `_char` and `_string` | the first index of `wanted` as an `i64`, or `-1` | 316 to 333 |
| `vec_string_at(values, index)` | a copy of one text of a borrowed `Vec<string>`; `day.names[i]` means it | 151 |
| `vec_copied_i64(values)`, also `_f64`, `_bool`, `_char` and `_string` | a second vector with the same elements; `values.clone()` means it | 247 to 370 |
| `vec_equal_i64(values, others)`, also `_usize`, `_u8`, `_f64`, `_bool`, `_char` and `_string` | whether both have the same length and equal elements; `values == others` means it | 387 to 411 |
| `vec_sum_i64(values)`, `vec_sum_f64(values)` | the sum from the first element on; `0` for none | 183, 185 |
| `string_pad_left(text, width, fill)` | `fill` in front as often as it fits into `width` characters | 525 |
| `string_pad_right(text, width, fill)` | `fill` behind, counted the same way | 470 |

The bytes are those of the function in the text of the program for module
`app.t`, the cost when an author keeps a changed one in the file; a longer
module name adds its length once.

- `parts.join(separator)` on a named `Vec<string>` and `text.ends_with(suffix)`
  on a text the source spells are the same calls. `string_starts_with` and
  `string_contains` are compiler-owned functions with their own
  [method spellings](METHOD-CALLS-V1.md).
- A pad counts characters, not bytes. A `fill` of one character pads to exactly
  `width`; a longer `fill` is added only while a whole one fits, and a text of
  `width` characters or more is returned as it is.
- `string_repeat` with a negative `count` and a pad with an empty `fill` fail
  with `semaprax.contract.v1` code 1. A result over the
  [longest text](#longest-text) fails as `string_concat` does.
- The calls chain without a spelled type: `let parts = text.split(" ");` and
  then `parts.join("+")`, or `string_join(string_split(text, ","), "-")`. A
  `for` reads a name, so write `let parts = text.split(" ");` before
  `for part in parts { … }` (`SPX-T284` otherwise).
- To read a number, `string_to_i64(text)` is the compiler-owned function: an
  `Option<i64>` that is `None` unless the text is an optional `-` and digits.
  The help for `text.parse()`, `parse_int(text)` and their kin names it.
- `i64(text)` and `f64(text)`, also `int(text)` and `float(text)`, are the number
  itself, as `string_to_i64(text).unwrap()` is. They mean the provided functions
  `i64_from_text` and `f64_from_text`. A text without a number fails with
  `semaprax.contract.v1` code 1 in `text_is_number`; use
  `string_to_i64(text).unwrap_or(0)` or a `match` where one may come. Given a
  number whose type the source shows, the same words convert it as `x as i64`
  does. A function of the file with one of these names is called instead.
- `string_to_f64(text)` reads an optional `-`, digits, optionally a point with
  digits, and optionally an `e` or `E` with an optional `+` or `-` and digits:
  `12`, `-0.5`, `1e+16`, `1E-5`, `2.5e3`. Every text that `string_from_f64`
  writes for a finite value reads back as the same bits. The value is the
  nearest `f64` to the whole text, however long it is, and the even one of two
  equally near, also below `2.2250738585072014e-308`. As Python's `float` does,
  it gives `inf` from `1.7976931348623159e308` on, where the nearest `f64` would
  need a larger exponent, and `0.0` for `1e-400`; both keep the sign.
- `None` answers every other text: `""`, `.5`, `5.`, `1.e5`, `1e`, `+1`, `inf`,
  `NaN`, `0x10`, `1_000`, and a text with a space anywhere. `f64(text)` and
  `float(text)` fail for these.
- `string_to_i64_radix(text, radix)` reads an optional `-` and digits in either
  case, without a `0x`. It reads every `i64`; `None` answers a larger number and
  every other text. Another `radix` is a contract failure.
- A `set` is the characters to remove, not a prefix: `"xxyx"` trimmed by `"xy"`
  is `""`. `string_trim(text)` is the compiler-owned function for ASCII
  whitespace. `text.trim_chars(set)`, `text.trim_start(set)` and
  `text.trim_end(set)` are the same calls.
- `text.chars()` is `string_chars(text)`, and `for c in text.chars()` is
  `for c in text`, which makes no vector. A vector holds at most
  16,777,216 characters.
- The vector functions have [method spellings](METHOD-CALLS-V1.md) too, and
  `v.sort();` is there. They take a borrowed vector, except the two that
  reverse. The numeric ones are in
  [Numeric Functions](NUMERIC-FUNCTIONS-V1.md#provided-functions).
- `f64_shortest_text(value)` is what `string_from_f64(x)` and an `f64` in a `{}`
  mean ([case and float text](STRING-PLUS-V1.md#case-and-float-text)); a file that
  prints one so gets it with `f64_exact_text`, `f64_limb_order`, `f64_placed_text`
  and the functions behind `f64_fixed_text`.
- `f64_fixed_text(value, scale)` is what a field such as `{:.2}` means; a
  file that prints an `f64` so gets it with `f64_large_text`, `f64_point_text`,
  `f64_whole_text`, `f64_limb_text`, `f64_scaled_round` and `f64_product_error`.
  A file that declares `f64_fixed_text` keeps its own meaning, and its float texts
  then call that function; one that declares another of these names with another
  text is refused with `SPX-S113`.

### Replace and character classes

Provided by the same rule as [split and lines](#split-and-lines): a file gets
the source of the ones it calls and does not declare.

| Function | Result |
| --- | --- |
| `string_replace(text, from, to)` | `text` with every `from` replaced by `to`, left to right; a replacement is not searched again, so `"aaa"` with `"aa"` to `"b"` is `"ba"` |
| `char_is_digit(c)` | `'0'` to `'9'` |
| `char_is_alpha(c)` | `'A'` to `'Z'` or `'a'` to `'z'` |
| `char_is_alnum(c)` | a digit or a letter of those |
| `char_is_whitespace(c)` | a space, or tab to carriage return (U+0009 to U+000D), as C's `isspace` |
| `char_is_upper(c)` | `'A'` to `'Z'` |
| `char_is_lower(c)` | `'a'` to `'z'` |

- The classes are ASCII: `'é'` is in none of them, like `string_to_upper` and
  `string_to_lower`, which are compiler-owned and change ASCII letters only.
- `string_replace` takes three `borrow str` parameters and returns a new
  `string`; `text` is not consumed. `text = string_replace(text, a, b);`
  replaces the name that was lent: the parser binds the result first, as
  `fmt` prints it (`let next = string_replace(text, a, b); text = next;`). It
  does so for every function of the file that takes the assigned `string` as
  `borrow str`.
- An empty `from` fails with `semaprax.contract.v1` code 1. A result over the
  [longest text](#longest-text) fails with `semaprax.runtime.v1` code 3, as
  `string_concat` does. The result grows by the same-owner append, so the
  work is linear in the lengths of the text and the result: about 30
  interpreter steps for each occurrence, and one million occurrences in a
  2 MB text take about a second natively.
- `text.replace(from, to)` on a text the source spells and `c.is_digit()` on a
  `char` literal or a name declared `char` are the same calls
  ([method spellings](METHOD-CALLS-V1.md)). The item of `for c in text` over a
  spelled text is such a name.

### Words and occurrences

Provided by the same rule as [split and lines](#split-and-lines).

| Function | Result |
| --- | --- |
| `string_words(text)` | a `Vec<string>` of the parts between runs of whitespace, none of them empty: `" a\tb\n"` has two and `" "` has none |
| `string_count(text, part)` | how often `part` stands in `text`, as an `i64`, left to right without overlap: `"aaaa"` holds `"aa"` twice |

- Whitespace is what `char_is_whitespace` names: a space, or tab to carriage
  return. A no-break space separates nothing.
- Both take `borrow str` values and consume nothing. An empty `part` fails with
  `semaprax.contract.v1` code 1.
- `text.words()` and `text.split_whitespace()` are the first call and
  `text.count(part)` is the second, on a text the source spells.
  `text.count("\n")` counts the line ends, as `wc -l` does.

### Strip a literal prefix or suffix

`string_strip_prefix(text, prefix)` and `string_strip_suffix(text, suffix)`
borrow both inputs as `str` and return a new owned `string`. Each removes
one matching literal at the indicated end. A nonmatching or empty literal
returns the text unchanged. The method spellings are `text.strip_prefix(prefix)`
and `text.strip_suffix(suffix)`.

For example, stripping `"ab"` from the start of `"abab"` gives `"ab"`.
`trim_start` and `trim_end` would remove every leading or trailing character
in the set, leaving an empty string in this example.

### Unicode scalar positions

A scalar ordinal starts at zero. Each combining mark counts separately.
The functions borrow `text` as `str` and scan from the start. The
position lookups return an `i64`. Their [method spellings](METHOD-CALLS-V1.md) work on a known
`string` or `str`. No import or vector of characters is needed.

| Call | Result |
| --- | --- |
| `string_scalar_at(text, ordinal)` | Unicode scalar value at the given ordinal, or −1 if absent |
| `string_byte_offset(text, ordinal)` | UTF-8 byte offset of the scalar, or the byte length for the boundary just after the last scalar |
| `string_find_scalar(text, needle, from)` | Ordinal of the first matching `char` at or after `from`, or −1 if absent |
| `string_substring(text, start, end)` | New string from the half-open scalar interval, with each bound clipped to `[0, count]`. Reversed bounds give an empty string |
| `string_char_at_or(text, index, fallback)` | New string containing the scalar at `index`, or the entire borrowed `fallback` if absent |

The ordinal arguments have type `i64`. For the three position lookups, a
negative position or one beyond the end returns −1. At the end, only the byte offset exists.
For example, `"".byte_offset(0)` returns 0 and `"".scalar_at(0)`
returns −1. In `"Aé🙂éé"`, ordinal 2 holds the scalar 128578, ordinal
3 starts at byte 7, and searching for `'é'` from ordinal 2 returns 5.
The decomposed accent at ordinal 4 does not form a match with the
preceding letter. For example, `"Aé🙂".substring(1, 3)` returns `"é🙂"`.
`"Aé🙂".substring(3, 1)` returns `""`, and `"Aé".char_at_or(2, "none")`
returns `"none"`. Negative and out-of-range indices select the fallback.

Both string-returning helpers take borrowed `str` inputs and return owned
`string` values. Arguments are evaluated left to right, including the fallback
when the index is present. `string_slice` keeps its byte-based behavior.

The compiler [provides these functions as source](#split-and-lines).
Each uses a text loop and can return early. For a complete traversal,
use `for c in text` once. Repeating an ordinal lookup for each position
can cost quadratic time. `str_char_at` and `string_find` continue to
take byte offsets.

### Longest text

`string_concat`, `+` and `+=` build a text of at most 16 MiB (16,777,216 bytes)
on the interpreter, native C11 and the default Web package. A longer result
fails with `semaprax.runtime.v1` code 3, and `string_format` with
`semaprax.string-format.v1` code 1. No other operation makes a text longer than
its input. These profiles have their own smaller limits:

| Profile | Limit | Outcome above it |
| --- | --- | --- |
| [Project v28 resource commands](PROJECT-MANIFEST-V28.md#resource-output) | 1 MiB a text | `semaprax.command-output.v1` code 1 |
| [`text-toolkit-v1` Wasm modules](WASM-TEXT-TOOLKIT-V1.md#limits) | 16 MiB for all live texts together | `kind` `capacity` with its cause |
| [`internal-strings-v1` Wasm modules](WASM-INTERNAL-STRINGS-V1.md) | 65,536 bytes a text | `kind` `capacity` with its cause |

All live texts and `Bytes` values of a default Web package hold at most 64 MiB
together. Beyond that the package throws an error.

### Status domain

`semaprax.text.v1`, adapter class, never retryable:

| Code | Meaning |
| ---: | --- |
| 1 | offset or index out of range, or `start > end` |
| 2 | a slice bound splits a UTF-8 character |
| 3 | file text is not valid UTF-8 |

A failure is the ordinary checked language status: it is sticky, cleanup
releases every live value exactly once, and no partial result is published.

### Ownership

Like `string_len`, every `string` operand is borrowed: a read of a `string`
binding allocates a clone that the call's cleanup region releases, and the
binding stays usable. `file_read_text` borrows a `str` view, exactly as the
`str_*` operations do; bind it first (`let path = arg_utf8(0usize);`).
Results are new owned strings. The operations are admitted in `while` and
`for` bodies exactly like the other `string_*` operations; each iteration
releases its own strings.

### Matching `string_to_i64`

The result is the compiler-owned `Option<i64>`. Match it directly:

```text
let value = match string_to_i64(field) { Option::Some { value: n } => n, Option::None {} => 0, };
```

[Owned String Loops v2](OWNED-STRING-LOOPS-V2.md) admits a match over this
Copy-payload variant in a loop body, including a named result reused across
iterations. Variant guards retain `SPX-T254`; scalar guards remain admitted.
Pattern errors use ordinary match
diagnostics (`SPX-M104` for an unknown payload field). Constructing a variant
inside a loop remains outside the bounded profile. The ordinary reference
interpreter profile retains its own carrier limits; admission in source and
HIR does not widen a backend's declared profile.

Independent matches in one function do not multiply its cleanup-replay cost:
a field parser may test each field with its own `match` in one function.
Cleanup replay compares such functions factored by cleanup state
([RFC 0003](RFC-0003-CLEANUP-AND-RESOURCE-ABI.md#factored-skeleton-comparison)).

## Command-line programs

A single `.spx` file whose `permit` set is a nonempty subset of
`fs.read`, `process.args.read`, `process.stderr.write`, and
`process.stdout.write` is a command-line program. It may also permit
[`clock.read`](#read-the-clock) and
[`process.stdin.read`](#read-standard-input). A file that permits exactly
`process.stdout.write`, written or implied by a `println`, is such a program
too ([Println](PRINTLN-V1.md#engines)):

- `semaprax run <file> [--native] -- <arg>...` passes the arguments after
  `--` to `args_len()` and `arg_utf8(i)`. A built program
  (`semaprax build <file> --target native`) receives its own argv. At most 16
  arguments of strict UTF-8, within the [input limit](#limits-of-one-run).
- `stdout_write` and `stderr_write` make at most one write per channel and
  path. A program that [repeats them](PRINTLN-V1.md#repeated-writes) uses
  `stdout_append` and `stderr_append`, within the
  [output limit](#limits-of-one-run) for both channels together. Each
  completed write is [published at once](PRINTLN-V1.md#when-output-appears).
- `main`'s `i64` result is the process exit status and is not printed. It
  must be in `0..=255`; anything else is reported (`SPX-F116` on the
  interpreter) and exits with 1.
- A checked failure (`semaprax.text.v1`, `semaprax.filesystem.v1`,
  arithmetic, contract) keeps what was printed before it, prints one line naming
  the status to stderr, and exits with 1. The interpreter then
  [locates the failure](INTERPRETER-V1.md#locate-a-run-time-fault).
- With `fs.read` permitted, `file_read_text` reads regular files **below the
  directory the program was started in**: relative paths only, no `.` or
  `..` components, no symbolic links (each component is opened relative to
  its parent without following links). Without `fs.read`, or on Windows, the
  call fails with `AUTHORITY_DENIED`. No write, directory, network, process
  or environment authority is reachable.
- `semaprax run` refuses `-- <arg>` for any other program and treats `-h` or
  `--help` after `--` as program arguments.

The profile admits exactly `stdout_write`, `stderr_write`, `stdout_append`,
`stderr_append`, `args_len`,
`arg_utf8`, `file_read_text`, `clock_read`, and `stdin_read` as host operations; anything else, such as
the byte-oriented `file_read`, is `SPX-T273`. `--json` on the interpreter
route prints a `semaprax.single-file-command.v1` envelope with `fuel`,
`outcome`, `stdout`, and `stderr`.

The single-file command interpreter also admits helpers taking owned `string`
or named `borrow str` and returning `string`, in addition to its existing data
signatures. The same closure-wide authority check precedes evaluation; this
adds no host operation, selected-entry signature or ambient authority.
Loop helper evidence is in `tests/language/loop_command_input_v1.rs`.

Both engines print one plain sentence first, `error: <meaning>`, for every
status that has a meaning: `error: file not found`. The interpreter knows the
place and adds it, `error: file not found at count.spx:20:16`; generated code
keeps only the kind. The lines that follow are unchanged: the interpreter
reports `single-file execution failed with language status {…} (meaning)` and
the failing expression, native C prints
`SEMAPRAX operation failure: <domain>/<code>`. Both exit with 1. A file
without effects keeps its short status line, which has no JSON.

### Provided command-line functions

Four functions are provided as source by the rule of
[more provided functions](#more-provided-functions): a file gets the source of
the one it calls and `fmt` leaves it out again.

| Function | Result | Effect |
| --- | --- | --- |
| `stdin_text()` | all of standard input as a `string`; input that is not UTF-8 fails the run as `string_from_utf8` does | `process.stdin.read` |
| `arg_i64(index: usize)` | the argument as an `Option<i64>`: `None` where there is no such argument or it is not an optional `-` and digits | `process.args.read` |
| `file_read_text_or(path: borrow str, fallback: borrow str)` | the text of the file, or `fallback` where `file_status(path)` is not 0 | `fs.read` |
| `file_read_text_result(path: borrow str)` | a `Result<string, i64>`: `Ok` with the text, or `Err` with the code `file_status(path)` answered | `fs.read` |

They grant nothing. Each declares the effect of the operation it calls, so
the file writes `permit { … }`, and `fmt` prints the
[`uses` line](PRINTLN-V1.md#a-permit-once) of every caller; without the `permit`,
`SPX-E102` names the whole set to write.

### `file_status`

`file_status(path: borrow str) -> i64` (`core.host.file-status`, effect
`fs.read`) answers what `file_read_text(path)` would meet, as a value. It
never ends the run:

| Answer | Meaning |
| --- | --- |
| 0 | a regular file that opens for reading and is at most 1 MiB |
| 1 | the path is not a relative path below the current directory |
| 2 | no such file |
| 4 | the file is larger than 1 MiB, or the run has no file operation left for the read |
| 5 | the host could not answer |
| 6 | reading is refused |
| 7 | not a regular file, or a link on the way |

The codes are those of `semaprax.filesystem.v1`, the ones a failed
`file_read_text` ends the run with. A program prints its own message with
them:

```text
let path = arg_utf8(0usize);
if file_status(path) != 0 {
    eprintln("cannot read the input file");
    return 2;
}
let text = file_read_text(path);
```

`file_read_text_or` and `file_read_text_result` are that check and that read
in one call.

- **The check and the read are two operations.** A file that is removed,
  replaced or grows past 1 MiB between them still ends the run at the read
  with status 1, exactly as without the check. Nothing holds the file open
  from one to the other.
- **The answer says nothing about the bytes.** A file that is not UTF-8
  answers 0 and ends the run at the read with `semaprax.text.v1/3`.
- **It is one of the 64 file operations of a run**, so a check and a read are
  two of them, and it answers 4 where the read after it would be the 65th.
  In a recording and in an `@expect` call rule it is a `file_read` call.
- The reference interpreter opens and reads the file to answer; native C11
  opens it and reads its size (`fstat`), without following links, exactly as
  the first half of its `file_read_text`. The default Web package asks for the
  [supplied files](#input-files-and-environment-of-a-web-package); every
  other WebAssembly module refuses a program that calls it (`SPX-W116`).

### Limits of one run

A single file has its own input and output limits. They are not the 65,536
bytes of the Project command profiles, which stay as they are.

| What | Limit | Over it |
| --- | --- | --- |
| Arguments and standard input together | 16,777,216 bytes, 16 arguments | status 2 before `main` runs; the refusal names the limit |
| Stdout and stderr together | 16,777,216 bytes | `semaprax.command-output.v1` code 1: status 1, nothing of the write over the limit published, and `error: one run may write at most 16777216 bytes to stdout and stderr together` |
| One file of `file_read_text` | 1,048,576 bytes, 64 file operations a run | `semaprax.filesystem.v1` code 4 |
| A `Bytes` value the program makes (`bytes_copy`, `bytes_zeroed`) | 131,072 bytes | `semaprax.byte-buffer.v1` code 2 for a copy of a longer view |

- The limits hold on the reference interpreter and in native C11. A native
  program holds its standard input in a static buffer of that size, whose
  unused pages are never touched, and at most 65,536 bytes of its output.
- The default Web package has the same output limit and sentence
  ([Println](PRINTLN-V1.md#engines)); the host holds the bytes. The
  `text-toolkit-v1` package keeps 65,536 bytes. The default package also has
  the input limits, with the same sentences.
- `semaprax test` answers a test from its declared inputs and keeps 65,536
  bytes for both.
- The standard input of a single file is one `Bytes` value of up to the input
  limit. It is no part of the 2 MiB of owned bytes that the program's own
  copies share.
- `semaprax run --json` prints one envelope
  (`semaprax.single-file-command.v1`) that holds both channels as arrays of
  byte values, two to four bytes of JSON for each byte written. The envelope
  is bounded by `--max-bytes`, 65,536 by default and at most 16,777,216. An
  envelope over it is refused whole with `SPX-F104`; nothing is truncated. A
  transcript of about 16 KiB fits the default and one of about 4 MiB the
  largest budget. Without `--json`, `--max-bytes` does not bound what the
  program writes.
- The list limit and the interpreter's step budget are separate: a long
  input that is split into lines meets them first.

### Exit status and the value of `main`

This is the rule for `semaprax run <file>` on the interpreter and with
`--native`, and the only place that states it:

| Single file | `main` returns | A run-time failure |
| --- | --- | --- |
| no `permit`: a calculation | the value on its own line; status 0 | status 1 |
| any `permit`, written or implied by a `println`: a command | both channels, then the value as the status | status 1 |

- A run-time failure is a false contract, an overflow, a division by zero, an
  index, key or slice out of range, a push over capacity, a refused
  conversion, a failed host operation, or recursion past the frame limit. It
  names the failure on stderr and ends with status 1 on both engines. What was
  printed before it stays, and stderr also says
  [how much that is](PRINTLN-V1.md#when-output-appears).
- A printed value has no range: `main` returning 300 prints `300` and the
  status is 0, because the value is not the status there.
- The value of a command-line program must be in `0..=255`. Any other value
  is a failure of its own: the output stays, the value is named on
  stderr with the position of `main` (`SPX-F116` on the interpreter) and the
  status is 1. It is never cut to its low byte. A help line names the way
  out for a `main` that returned its answer: end `main` with `0`, and print
  the result with `println(string_from_i64(value));`.
- `run <file> --profile fused-construction-v1 --native` follows the same
  rule for a failure.
- Status 2 is a refused invocation: arguments for a program that takes none,
  or standard input that does not fit.

An executable that `build --target native` makes from a file without `permit`
is not a `run`: it keeps the statuses of the generated C `main`, 70 for a
contract, 71 for arithmetic and 73 for any other failure. One built from a
printing or command-line program follows the table.
[Tests](../tests/language/command_exit_status_v1.rs) compare the engines.

The same holds for a Project whose manifest selects no command profile:
`semaprax run <dir>` ends a failure with status 1, and the executable that
`build <dir> --target native` makes ends the same failure with 70, 71 or 73.

### Read standard input

`stdin_read() -> own Bytes` (`core.host.stdin-read`) returns the bytes of
standard input. The module must permit `process.stdin.read`, and each function
that reads, directly or through a call, must declare it.

```sh
printf 'hello\n' | semaprax run count.spx
printf 'hello\n' | semaprax run count.spx --native
```

- Standard input is read whole before `main` starts. It shares 16,777,216
  bytes with the arguments ([limits](#limits-of-one-run)); a longer input is
  refused with status 2 before the program runs, with `SEMAPRAX single-file
  command: stdin and arguments must be at most 16777216 bytes together`.
  The `Bytes` value of `stdin_read()` is as long as the input, and its view
  is read, ranged and turned into text at that length. A `bytes_copy` of a
  view over 131,072 bytes is refused as a copy of a long text is.
- One path calls `stdin_read` at most once (`SPX-T267`).
- `println` may repeat, also in loops, as in any
  [printing program](PRINTLN-V1.md#repeated-writes).
- A Project reads standard input through its manifest's command profile; this
  section is about a single file.
- `stdin_stream_open` and `stdin_stream_next` need such a Project. A single file
  that permits `process.stdin.read` is refused with `SPX-T273` if any function
  calls them, even one that `main` does not reach.

### Input, files and environment of a Web package

`semaprax build app.spx --target web -o web` builds a single file that permits
nothing beyond `process.args.read`, `process.stdin.read`, `fs.read`,
`process.environment.read`, `clock.read`, `process.stdout.write` and
`process.stderr.write`. The program that loads the package supplies the input:

```js
const { instance, output } = await instantiateBytes(bytes, {
  args: ['--upper', 'word'],
  stdin: 'one\ntwo\n',
  files: { 'data/words.txt': 'one\n' },
  env: { LANG: 'en' },
  clockMs: Date.now(),
});
const status = instance.exports.semaprax_main();
```

- `args` is an array of strings and `stdin` a `Uint8Array` or a string; an absent
  option is empty. `instantiate(url, options)` takes the same options.
- The checks are those of `run`: at most 16 arguments without a NUL, and at most
  16,777,216 bytes together with standard input. Loading fails with the sentence
  that `run` prints. A string that is not well-formed Unicode is refused too.
- `args_len`, `arg_utf8`, `arg_i64`, `stdin_read` and `stdin_text` answer as in the
  other engines. Every call of `semaprax_main` reads the same input again.
- The value of `semaprax_main` is what `run` would take as the exit status. Nothing
  checks its range, and the program does not end the process.
- The page of the package supplies the time of its load and no other input.
- `files` is an object with the contents of each file, a `Uint8Array` or a string,
  by its path. The package copies them when it loads and reads nothing else: no
  request, no disk. A path that `file_read_text` refuses, such as `./a` or `/a`,
  fails the load.
- `file_read_text` and `file_status` answer as in the other engines: 2 for a path
  that is not in `files`, 7 for a directory of a supplied file, 4 for a file over
  1 MiB or an operation past the 64 of one call of `semaprax_main`. Paths are
  compared byte by byte, also where the disk of `run` ignores case.
- Without `files` the program may read nothing, and each read fails with 6. The
  option [`fileReadText`](WASM-TEXT-TOOLKIT-V1.md) supplies a function instead; the
  two exclude each other.
- `env` is an object of strings by name; an absent one is empty. `env_len`,
  `env_name_utf8`, `env_value_utf8` and `env_get_or` read it, in the
  [order and with the limits](BOUNDED-ENVIRONMENT-IO-V1.md#snapshot-contract) of
  the other engines: 256 variables, 65,536 bytes of names and values. The runtime
  never looks at the environment of the process. `semaprax run` still refuses such
  a file; `semaprax test` answers it from `@given_env`.
- `clockMs` is the time that `clock_read` returns, an integer of milliseconds since
  1970. Every call on one instance reads the same time; load the package again for
  another. A program that reads the clock does not load without a time, or with one
  outside the [bounds](#read-the-clock).
- `random` grants a budget of [host randomness](HOST-RANDOMNESS-V1.md#grants). A
  program that permits `random.read` and draws does not load without it.
- A file with any other permit is refused, with `SPX-W116` if it prints and
  `SPX-W114` otherwise. Other Web packages take no arguments, no standard
  input and no environment.

### Steps and input

The interpreter stops a run at its step budget; native C11 and the Web have none.
Without `--max-steps`, `semaprax run` has 160,000,000 steps, the largest budget;
`--max-steps N` lowers it to exactly `N`. A case of `semaprax test` has
10,000,000, and with declared inputs 200 more for each byte of the arguments, of
standard input, and of each file that `file_read_text` has read, up to 50,000,000.
The `max_steps` of `--json` is the budget the run had at its end.

One pass that looks at every character costs this much:

| Work | Steps |
| --- | --- |
| `for c in text` | 21 for each byte of ASCII |
| `string_to_upper`, `string_to_lower` | 39 for each byte of ASCII |
| `string_chars` | 22 for each character |
| `string_split`, `string_lines` | 47 for each field, 52 for each line |
| `string_join`, `string_replace` | 29 for each part, 30 for each occurrence |
| `string_words`, `string_count` | 73 for each word, about 90 where tabs or returns separate, 16 for each occurrence |
| `string_repeat`, `string_pad_left`, `string_pad_right` | 15 for each copy |
| `string_trim_chars`, `string_trim_start`, `string_trim_end` | 35 for each byte removed, none for the others |
| `string_trim`, `string_find`, `string_contains`, `string_len_chars`, `string_ends_with` | the same for every length |

So the default suffices for five passes over any input of up to 250,000 bytes in
all, and for one `string_to_upper` of a file of the largest size, 1 MiB.

A test with [declared inputs](PROJECT-TEST-CASES-V1.md#declared-inputs) has the
same budget for the answers it declares, so input that `run` handles does not
exhaust the steps of `semaprax test`. A run under `--policy` has a
[fixed budget](HOSTED-COMMAND-BUDGETS-V1.md): 1,000,000 unless `--max-steps`
names another.

### Reusing overlapping searches

Ordinary unmetered native code can keep two integers for one
`string_find` site per loop. Both strings must already be in scope as
immutable owners with their own storage. The loop entry resets the pair.
No pointers or string bytes are saved. The caller still evaluates every
argument on each visit. Mutable strings, views and strings bound inside
the loop use ordinary search.

If the first hit from byte `p` is at `h`, every start in `[p, h]` has the
same first hit. A miss covers all later starts. For a start before `p`,
only starts strictly before `p` need a new search. Including up to
`needle_length - 1` bytes beyond that boundary covers every match crossing
it. If that search misses, the old answer still applies. Moving past a hit
starts a fresh search. Invalid offsets and empty needles use the ordinary
checked operation and leave the pair unchanged.

### Flags that grant

A single file reads below the current directory and nothing else. Three flags
of `semaprax run <file>`, on the interpreter and with `--native`, grant more
for one run. Each may be given more than once: at most 8 directories and 64
variables.

| Flag | The module permits | What the program gains |
| --- | --- | --- |
| `--allow-read <dir>` | `fs.read` | `file_read_text` and `file_status` take a path that begins with `<dir>/` |
| `--allow-write <dir>` | `fs.write` | `file_write_new` and `file_write_atomic` take a path that begins with `<dir>/`, and no other path |
| `--allow-env NAME` | `process.environment.read` | the snapshot that `env_get_or` walks holds `NAME` when it is set |

A fourth flag, `--allow-random BYTES`, may be given once, on the interpreter
only. It grants a budget of [host randomness](HOST-RANDOMNESS-V1.md) to a module
that permits `random.read`.

```text
semaprax run report.spx --allow-write out --allow-env HOME -- q3
```

The module still declares the permit. A flag never adds one: a flag whose
permit the module lacks is refused. A module that permits `fs.write` or
`process.environment.read` does not start without the flag, and the refusal
names it. Each refusal is one line on stderr, before `main` starts, with
status 2.

For files and Project programs, `run --native` clears the child environment and
passes only variables named by validated `--allow-env` flags that are set in
the CLI's environment. An empty value stays empty and an unset name stays
absent. Values pass through as raw bytes for the runtime to validate. Grant
loader or runtime settings with care, since they can affect the process
before `main` starts. On Windows the CLI retains `SystemRoot` for startup.

A path names a file in such a directory by beginning with the directory as the
flag writes it (a `/` at the end of the flag does not count), then `/`: with
`--allow-read /srv/data` the path is `/srv/data/a.csv`, with `--allow-write
out` it is `out/a.txt`. What follows has the grammar of every path of a single
file: no `.`, `..` or empty part, no `\`, `:` or NUL; otherwise the status is
`semaprax.filesystem.v1` 1. A write to any other path has status 6.
Reading below the current directory is unchanged, and a directory to write in
is not one to read.

The directory is opened once, before `main` starts, as a shell resolves its
path, links included; from then on the open directory is the scope, so
renaming it or a parent changes nothing. Below it each part of a path is opened
without following a symbolic link (status 7). `file_write_new` never opens a
name that exists (status 3, also for a link); `file_write_atomic` writes a
temporary file beside the name and renames it over a regular file or a free
name, so a second name of a file outside the directory is replaced and that
file is unchanged. One write takes at most 65,536 bytes, the writes of one run
1,048,576 bytes, and every read, question and write is one of its 64 file
operations. The interpreter measures the steps of a run that ran out of them
by running it again; a program that permits `fs.write` is not run twice.

Not confined: a file that already has a second name in a directory to read is
read, and a directory that another process moves out of the scope while one
operation walks through it still receives that operation. The flags give no
protection against another process that may write in the directory.

An executable built from a file that permits `fs.write` or
`process.environment.read` takes the same flags before its own arguments, with
`--` after the last flag. An executable built from any other file does not take
`--allow-read`; `run --native` does. These flags also apply to a [Project program](PROJECT-PROGRAM-V1.md#rules).
A Web package does not take them, and Windows has none of them.

### Read the clock

`clock_read() -> i64` (`core.host.clock-read`) returns the time in milliseconds
since 1970-01-01T00:00:00Z. The module must permit `clock.read`, and each
function that reads the time, directly or through a call, must declare it.

```spx
module clock.show;
permit { clock.read, process.stdout.write }

@id("app.main")
fn main() -> i64
    uses { clock.read, process.stdout.write }
{
    println(string_from_i64(clock_read()));
    0
}
```

- **One time per run.** The host samples its clock once, before the program
  starts, and supplies the value like an argument. Every read in one run
  returns the same number, so a program cannot measure its own duration.
- **Bounded.** The value is in `0..=253402300799999`, the years 1970 to 9999.
  A host with another time does not start the program. A read cannot fail.
- **Never ambient.** Contracts refuse the call (`SPX-T270`) and so do constants,
  so compiling a program does not read the time. A host that supplies no clock
  refuses the program before it runs.

`semaprax run`, `run --native` and a built native program supply the system
clock. A test fixes the time: with
[`"clock": {"fixed_ms": N}`](HOSTED-COMMAND-BUDGETS-V1.md#grant-a-clock) in a
command policy, with `hosted_interpreter::execute_source_command_at` in Rust, or
with `-DSPX_HOST_CLOCK_MS_V1=N` when compiling the emitted C. A single-file test can declare
[`@given_clock("1700000000123")`](PROJECT-TEST-CASES-V1.md#a-given-clock)
or receive the time from the Rust runner `declared_inputs::tests_at`. A default Web package
takes it as [`clockMs`](#input-files-and-environment-of-a-web-package); the web
profiles do not admit `clock.read`.

#### Time in a Project

To require the same explicit time throughout a run, pair `clock.read` with
[`clock.pinned`](DETERMINISTIC-PROVIDERS-V1.md) and supply `--fixed-clock-ms N`.

The fixed-effect Project profiles refuse `clock.read` (`SPX-G172`).
[Joined programs](PROJECT-PROGRAM-V1.md) have their own run permissions.
Project tests cannot declare `@given_clock`. A Project that needs the time
takes it as data: write the logic as a function with a parameter such as
`now_ms: i64`, and let the host pass the value. A web or component caller passes
it as an argument of the export. A source command reads it from its arguments,
for example `app --now-ms "$(date +%s)000"`. A test calls the same function with
a fixed number.

## Backends

| Backend | Behavior |
| --- | --- |
| Reference interpreter | Executes all six; the command-line route uses a read-only scoped provider rooted at the current directory (Unix). |
| Native C11 | Executes all six in length-delimited String profiles; `file_read_text` only in the command-line profile (`SPX-B103` elsewhere). |
| Core Wasm | The [`text-toolkit-v1` web profile](WASM-TEXT-TOOLKIT-V1.md) runs them, also in [programs that print](PRINTLN-V1.md#engines). Lanes without it refuse. |

## Evidence

`tests/language/text_toolkit_v1.rs` round-trips the corpus through the
canonical formatter and the graph (asserting each `callee` identity), runs it
on the interpreter and on C11 at `-O0` and `-O2` under an allocation-counting
allocator that requires zero live allocations after every case, including
text failures inside loops, pins the Wasm refusal and the misuse diagnostics,
and drives `semaprax run` and `semaprax run --native` with arguments, files,
exit statuses, usage errors, missing and escaping paths, and invalid UTF-8.

## Not in v1

Sorting, sets, `<` on strings, number formatting with padding or decimals,
appending output in several writes, reading stdin, and the Core Wasm lowering
of these operations. [String Collections v1](STRING-COLLECTIONS-V1.md) adds
`Map<string, i64>` and `string_compare`.
