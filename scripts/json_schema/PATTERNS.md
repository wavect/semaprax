# String patterns in extended validators

This page describes the default pattern language. The installed engine
also offers [an explicit Go syntax profile](RE2.md) with different escape,
dot and case-folding semantics.

Use `--extended` with the [schema generator](README.md) to check a decoded
string or a property name. For example, this schema accepts `"AB-12"` and
`"AB-\u0031\u0032"`. It rejects `"xAB-12"` and `"AB-٢٣"`.

```json
{"type":"string","pattern":"^[A-Z]{2}-\\d{2}$"}
```

JSON unescaping comes first. The JSON source needs two backslashes to
pass one to the pattern parser. Unicode scalar values are compared exactly,
without normalization or case folding. A raw UTF-8 emoji and its equivalent
JSON surrogate pair each consume one step. The JSON scanner validates the
whole document before the first schema check.

## Syntax after JSON decoding

- Search starts at **any** position. `cat` matches `bobcat`. Use `^cat$`
  for a whole string. The anchors assert absolute start and end, including
  inside groups and alternatives. `$` never skips a final newline.
- Juxtaposition concatenates atoms. `a|bc` matches either `a` or `bc`.
  Both `(ab)` and `(?:ab)` group atoms. No captures are returned. Empty
  patterns, groups and alternatives can match an empty substring.
- A single postfix `*`, `+`, `?`, `{m}`, `{m,}` or `{m,n}` repeats the preceding
  atom or group. Bounds are decimal ASCII integers with `m ≤ n`. Anchors
  cannot be quantified directly.
- A dot matches one scalar except LF, CR, U+2028 and U+2029. Nonempty
  classes accept literals, inclusive ascending ranges and leading negation,
  for example `[A-Za-z0-9_]`, `[α-γ]` and `[^/]`. For a literal hyphen
  put it first or last, or escape it. `\d` means `[0-9]`, including in a
  class. Range endpoints must each be a single scalar.
- Outside classes, `\p{L}` matches one Unicode letter. For example, the
  JSON schema `{"pattern":"^\\p{L}+$"}` accepts strings containing only
  letters and rejects empty strings. Use `(\p{L}|[0-9])` to combine it
  with digits.
- Escape any of `^ $ \ . * + ? ( ) [ ] { } | /` with a backslash for a
  literal. `\t`, `\n`, `\r`, `\f`, `\v`, `\xHH` and `\uHHHH` also denote single
  scalars. A surrogate in a regex hex escape is refused. Use a literal
  supplementary scalar or a surrogate pair at the JSON layer.

The dialect is smaller than the [RE2 syntax](https://github.com/google/re2/wiki/Syntax)
used as a comparison for AILANG. It omits flags, POSIX classes, other
Unicode properties, word boundaries, lazy quantifiers and shorthands such as
`\s` and `\w`. RE2's default dot excludes LF alone. This dialect follows
[ECMAScript's Unicode dot](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Regular_expressions/Wildcard)
without dotAll. It omits ECMAScript lookaround, backreferences, empty
character classes and set operations. There is no host regex fallback.

## Pinned Unicode letters

The [frozen table](letter_bounds.py) was generated offline with
CPython 3.14.2's bundled [Unicode 16.0.0 data](LICENSE-Unicode). It records each transition
into or out of a letter range by inspecting `unicodedata.category` from
U+0000 through U+10FFFF. The letter categories are
`Lu`, `Ll`, `Lt`, `Lm` and `Lo`. A precomposed `é` is one letter.
In `e\u0301` the combining mark is a separate scalar outside those categories.
Both `"𐐀"` and the JSON escape pair `"\uD801\uDC00"` represent one letter.
Other properties, `\P{L}` and property escapes inside classes are refused.

The [emitter](letters.py) generates a single classifier per module when
needed. It packs three 21-bit range boundaries into each nonnegative
signed 64-bit integer. A binary search counts the boundaries up to and
including the scalar. An odd count selects the letter half of the DFA
alphabet. A literal or range applies to both halves. The matcher uses no
host Unicode service. Ordinary generation reads the frozen table and works
independently of the Python installation's Unicode version.

To reproduce the table offline use a Python with
`unicodedata.unidata_version == "16.0.0"`, such as CPython 3.14. The
regeneration command refuses any other version. With a private scratch
directory set in `TMPDIR`, verify the bytes before replacing the table.

```sh
D=scripts/json_schema
out=$(mktemp "$TMPDIR/letters.XXXXXX")
python3 -B -I "$D/letters.py" > "$out" && cmp "$out" "$D/letter_bounds.py"
```

## Bounds and diagnostics

A schema can contain 32 distinct decoded patterns. For each one the
[compiler](patterns.py) limits the text to 256 UTF-8 bytes, group nesting
to 16 and each explicit count to 32. It expands the expression to a
nondeterministic automaton with up to 256 states and 512 edges, including
boundary assertions. Determinization allows 64 states and 512 scalar
intervals summed across the rows after merging adjacent equal destinations.
A small pattern can exceed a limit, for example `[01]*1[01]{6}$`.

Admission reports the schema pointer for a non-string pattern
(`pattern-type`), malformed syntax (`pattern-syntax`), a refused construct
(`pattern-unsupported`), a compilation cap (`pattern-limit`) or too many
patterns (`pattern-count`). The generator and compiler also apply their
ordinary output and execution limits.

The generator sorts distinct pattern texts and emits a shared pair of
functions for each. Only numeric transitions reach the source. A start
loop considers every possible offset, and a final loop retains a successful
match. Each decoded scalar selects one transition with no backtracking,
recursion or input-sized buffer. For a fixed schema the matcher takes
linear time in the string length and constant extra space.

[Focused tests](test_patterns.py) compare the automaton against Python's
ASCII-mode regular expressions on shared syntax. Separate examples pin
line breaks, Unicode scalars, malformed input, resource limits and reuse.
