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
