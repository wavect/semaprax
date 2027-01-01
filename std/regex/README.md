# Bounded regular expressions

Status: Partial alloc-tier package written in SEMAPRAX.

`std.regex` compiles a pattern supplied at run time and finds, extracts, replaces
and splits UTF-8 text. It is ordinary checked source with no effects. For a
fixed pattern, one search is linear in the bytes it scans. Finding successive
matches can scan the same suffix repeatedly. Repeated searches with a choice and
a loop first record ASCII bytes present in the text, then prune states that cannot
reach acceptance without an absent literal. Thus `a.*z|a` on repeated `a` bytes
avoids rescanning each suffix. Other patterns can still take quadratic work across
all matches, including when a required literal occurs somewhere in the text but
not in each remaining suffix. One work budget covers the entire call.

Use it from an `owned-data-api.v1` project with `std.regex = "^0.1.0"` in
`[dependencies]`. [examples.spx](src/examples.spx) is a complete caller.

| Function | Result |
| --- | --- |
| `compile(pattern)` | reusable `Pattern`; check `pattern_fault` first |
| `pattern_fault(pattern)`, `pattern_fault_offset(pattern)` | code, and byte offset or -1 |
| `group_count(pattern)` | capturing groups |
| `find_all(pattern, text, limit, work)` | `Matches`, the first `limit` matches |
| `match_fault(matches)`, `match_fault_offset(matches)` | code, and text offset for codes 1 and 5 or -1 |
| `match_count(matches)`, `work_used(matches)` | `i64` |
| `capture_start(matches, index, group)`, `capture_end(…)` | byte offset or -1 |
| `field_count(matches)`, `field_start(matches, index)`, `field_end(…)` | the text between the matches |
| `replace_all(pattern, text, template, work)` | `Content { data, fault }` |
| `template_fault(pattern, template)` | byte offset of the first fault, or -1 |

To test for a match, call `find_all` with limit 1. To split, call `find_all` and
read the fields. With `limit` matches the last field holds the rest of the text.

## Dialect

The dialect is a subset of RE2 syntax.

| Form | Meaning |
| --- | --- |
| `x`, `é` | that Unicode scalar value |
| `.` | any scalar except line feed |
| `[a-zé]`, `[^…]` | class of scalars, ranges and the sets below |
| `\d \w \s`, `\D \W \S` | ASCII digits, word characters and `[\t\n\f\r ]`; their complements over all scalars |
| `\a \t \n \v \f \r`, `\x41`, `\x{2603}` | one scalar |
| `\` and ASCII punctuation | that character |
| `(…)`, `(?:…)`, `a\|b` | capturing group, plain group, alternatives |
| `* + ? {n} {n,} {n,m}` | greedy repetition; a following `?` makes it lazy |
| `^ \A`, `$ \z` | start and end of the text, not of a line |
| `\b \B` | ASCII word boundary and its absence |

- The leftmost match wins. Among matches with the same start, the earlier
  alternative and then the quantifier's preference decide.
- Matching compares scalar values. There is no case folding, normalization or
  grapheme handling.
- Spans are byte offsets into the text. They always lie on scalar boundaries.
- Group 0 is the whole match. Groups are numbered by their opening parenthesis. A
  repeated group keeps its last participation; a group that took no part has -1.
- After an empty match the search moves on by one scalar. An empty match directly
  after the previous match is not reported.
- An empty match at the start of the text does not split off a field. Empty text
  is one empty field; for an empty pattern Go returns none.

In a template `$1` and `${1}` insert a group, which is empty if it took no part,
and `$$` inserts a dollar sign. Any other `$`, an unknown group and `$1` directly
before a letter, digit, `_` or non-ASCII character are refused.

These forms are refused, although RE2 accepts some of them: flags, named groups,
Unicode properties, POSIX classes, `\Q…\E`, octal escapes, a quantifier on an
assertion, and a literal `{`, `}` or `]` without a backslash. A `-` inside a class
must come first, last, in a range or after a backslash. Look-around and
backreferences are refused, as in RE2.

## Faults

| Code | Meaning |
| --- | --- |
| 1 | Malformed UTF-8 in the pattern or the text |
| 2 | Pattern over a size limit |
| 3 | Malformed pattern |
| 4 | Unsupported construct |
| 5 | Text over 65,536 bytes |
| 6 | Work limit reached |
| 7 | Spans or replaced text over the result limit |
| 8 | Malformed template |
| 9 | Refused pattern, negative `limit`, or `work` outside 1 to 8,000,000 |

Compilation checks the pattern byte limit first, then UTF-8 for the entire
pattern, then syntax from left to right. A missing part is reported at the
pattern length, and a bad repetition or class member where it starts.
A search or replacement with a fault has no matches, no fields and no output
bytes.

## Limits

| Subject | Ceiling |
| --- | --- |
| Pattern | 1,024 bytes |
| Compiled instructions, with repetitions written out | 512 |
| Scalar ranges over all classes | 256 |
| Capturing groups | 15 |
| Nested groups | 32 |
| Repetition count | 1,000, within the instruction limit |
| Text | 65,536 bytes |
| Span table | 65,536 bytes: 10,919 matches without groups, 682 with 15 |
| Template | 4,096 bytes |
| Replaced text | 65,536 bytes |
| `work` | 8,000,000 units for one call |

One unit is one visited instruction, one copied capture offset, one tested range or
one template step, one byte in the presence scan, or one instruction inspected
by the reachability analysis. The meter is read between steps, so a call may finish the step
in which it reaches the limit before it is refused.

- The caller keeps the text and the spans together. Spans used with another text
  give wrong answers or a checked failure, never a read outside the bytes.
- `compile`, `find_all` and `replace_all` allocate, so they cannot be called in a
  `while` loop (`SPX-T267`). One path admits 2,097,152 bytes; a search is charged
  182,896, a replacement 248,432 and a compilation 6,576.
- Interpreter steps are a separate limit. The default 1,000,000 steps suit short
  texts only; raise `--max-steps` for longer ones.

## Evidence

[cases.json](../../tests/project/standard_library/regex_oracle/cases.json) holds
the shared subset with handwritten results. The package is compared with it on
every engine, and a [Go program](../../tests/project/standard_library/regex_oracle/main.go)
compares it with Go's `regexp`, an independent RE2 implementation. On macOS arm64 all
26 shared cases agreed with Go 1.27.5, the interpreter, native C11 at both
optimization levels and Core Wasm. Separate cases check refusals, empty matches
reached after scanning, and exhaustion without partial output.

The ignored [measurement](../../tests/project/standard_library/regex.rs)
`standard_library::regex::record_extraction_measurement` matched 128 fields
in 64 UTF-8 records (1,024 bytes). One local run on macOS arm64 took 4.54 s
for the debug interpreter, 362 ms and 338 ms for the Clang `-O0` and `-O2`
processes, and 356 ms for one Node process running the Wasm entry four times.
The interpreter timer covers entry execution. The other timers include
process launch and exclude compilation. These are smoke measurements with
different timing boundaries. They do not establish comparative throughput.

The [repeated-match benchmark](../../benchmarks/cross-language-v1/ailang/regex/README.md#repeated-matches-in-ailang-1100-and-semaprax)
checks every byte span against known record boundaries. For `a.*z|a` on
128 copies of `a`, pruning reduced work from 111,439 to 3,360 units.
The three-engine regression also checks captures, work growth on doubling
the text and refusal one unit below the required budget.
