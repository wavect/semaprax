# Local AILANG and SEMAPRAX formatter comparison

This experiment exercises the installed AILANG v1.1.0 `fmt` stdout route and
SEMAPRAX `fmt` file route on paired, language-specific modules. LF and CRLF
inputs place distinct markers in the header, between declarations, inside the
function, on a trailing expression comment, after the declaration, and inside
a comment-like string. Additional paired fixtures cover a simple header comment,
a nested conditional and two identical comment lines. The `without_end`
pair removes only the final standalone comment from `internal_lf`. The
`only_end` pair isolates a final comment after a single simple declaration. A malformed signature is
a separate refusal control: both checks must explicitly fail with exit 1, AILANG
formatting must exit 3, SEMAPRAX formatting must exit 1, neither may emit a
partial stdout result, and neither may alter its input.
Both original valid sources must pass their compiler's ordinary check before
formatting. The report retains exit codes and hashed check outputs; unparseable
AILANG check output is represented as unknown, not as a successful check.

For each successful format, the report records exact UTF-8 bytes and pinned
`o200k_base` and `cl100k_base` token counts for the input, formatted source,
and each formatter's stdout and stderr. It rechecks the formatted source and
formats a second time to test byte stability. Marker validation compares the
complete ordered sequence and comment/string/code classification, including
uniqueness. The duplicate-text case separately checks that exactly two complete
comment lines with the same text remain. This is a bounded fixture scanner, not a general language lexer or
a proof of unchanged program semantics. Refusals report whether the original
file remained byte-identical and include at most the first 512 stderr bytes
(decoded with replacement) plus an explicit truncation flag, so the cause can be
inspected. An AILANG stdout invocation must not alter its
input even on success. A changed marker result is reported, not silently
converted into a passing preservation claim. The tools and script hashes,
AILANG version-output hash, tokenizer identities and exact input/output hashes
bind each local observation; they do not prove build provenance.

These are paired scenarios, not identical programs or equivalent API wires:
SEMAPRAX writes the source file, whereas AILANG returns formatted text on
stdout. Output costs do not include input requests, model interaction, process
startup or reasoning. Formatting refusal does not establish a compiler defect;
the report records it as an observation. Results depend on the measured binary
and current checkout and do not imply hosted or future behavior.

Run the focused mutation controls and measurement with binaries already built
and an existing directory on the SSD:

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/formatting -p 'test_measure.py'
python3 -I -B benchmarks/cross-language-v1/ailang/formatting/measure.py --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/formatting-local.json"
```

The measurement isolates HOME and TMPDIR under scratch and limits Go scheduling
to one thread. Review the receipt and copy it to `local.json` only for a
recorded measured revision. The versioned `semaprax.ailang-formatting.v2` receipt describes this expanded
fixture set; earlier observations belong to their original script and fixtures.

## Human review of SEMAPRAX source

The [width capture](widths.json) compares ordinary `fmt` with
[`fmt --readable`](../../../../docs/CANONICAL-COMMENTS-V1.md#readable-layout)
in the same local build. The first two inputs include every source in the
project, including tests. Support desk uses its application file alone.
Each pair goes from canonical to readable. Widths count Unicode scalar
values and p95 is the nearest-rank 95th percentile.

| Input | Max width | p95 width | Source bytes | cl100k tokens | o200k tokens | Edit bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Indexed updates | 683 → 100 | 100 → 73 | 7,775 → 8,569 | 2,406 → 2,542 | 2,439 → 2,575 | 826 → 106 |
| std.list | 421 → 100 | 103 → 77 | 26,192 → 27,720 | 7,850 → 8,164 | 7,859 → 8,171 | 714 → 54 |
| Support desk | 404 → 114 | 115 → 66 | 13,159 → 14,405 | 3,564 → 3,789 | 3,562 → 3,787 | 680 → 154 |

Each single edit replaced one line in both layouts. The last column counts
the UTF-8 bytes of the removed and added lines, excluding diff markers and
line endings. The edits change a comparison constant, an error status and
an application label respectively. Human review sees a smaller changed
region, while an agent reading the whole application pays for more tokens.
The width target is soft. The formatter leaves indivisible items intact.
Use `--print` for review without changing the project's canonical files.

The [driver](widths.py) formats temporary copies twice, checks idempotence
and requires byte-for-byte recovery of canonical source before and after the
edit. It counts tokens per file using tiktoken 0.12.0 with cached
`cl100k_base` and `o200k_base` tables. Run it at the repository root.

```sh
python3 benchmarks/cross-language-v1/ailang/formatting/widths.py \
  --semaprax "$SPX" --scratch "$SCRATCH"
```

## Checking readable projects

Starting from the readable layout, the usual round trip runs `fmt .`,
`check . --json` and `fmt --readable .`. The [read-only check](../../../../docs/CANONICAL-COMMENTS-V1.md#check-the-readable-layout)
runs `check . --readable --json` once. It produced identical check output
and diagnostics on all three projects and rewrote zero bytes.

| Project | Round trip bytes rewritten | Round trip median (ms) | Read-only median (ms) |
| --- | ---: | ---: | ---: |
| indexed-updates | 16,040 | 211.0 | 148.3 |
| analytics-pipeline-project | 3,030 | 308.1 | 165.6 |
| config-validator-project | 1,554 | 73.3 | 42.3 |

The [driver](check_readable.py) alternates which workflow runs first in
four pairs on temporary copies. It checks file contents, inode numbers and
modification times after each process. Bytes rewritten count the new sizes
of changed files after each call. Every round trip restored the original
bytes. Wall times include process startup and exclude snapshots. These
[local debug-build measurements](check_readable.json) include the binary
digest and project revisions. Timings depend on the machine and build.

Run from the repository root with an existing scratch directory.

```sh
python3 benchmarks/cross-language-v1/ailang/formatting/check_readable.py \
  --semaprax "$SPX" --scratch "$SCRATCH"
```
