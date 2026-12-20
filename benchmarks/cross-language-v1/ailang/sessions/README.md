# Check response cost and latency

[Review VII](../../../../docs/AILANG-SEVENTH-REVIEW.md) interprets the
[local checker observations](local.json) and the separate
[checked source exchange](exchange.json). The experiments reuse the
[width and depth ladder](../nesting/README.md) with the same AILANG v1.1.0
release. The earlier receipt binds the original cases, footer revisions
and refusal diagnostics. Tool hashes live in each new receipt.

## Reproduce

Use absolute paths to trusted local binaries, an existing private scratch
directory, Python 3.11 or newer, `tiktoken==0.12.0` and both prepopulated
vocabularies. Use a host sandbox denying network and home access. Temporary
directories, HOME and timeouts alone cannot provide confinement. Run each
command separately. macOS and Unix pipes support the session timing driver.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/sessions -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/sessions/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/checks.json"
python3 -I -B benchmarks/cross-language-v1/ailang/sessions/source_exchange.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/source-exchange.json"
```

## What the receipt means

`measure.py` compares all twelve generated pairs and includes three
SEMAPRAX-only controls for a warning, a parse failure and multiple name
errors. `rows` records costs once after four passes agree. Each pass rotates
the order of the four individual tools for paired cases. Cases retain their
order, so width 4 is always the first interactive request. Session modes
alternate order across passes. The full response must match the initial
standalone reference. The verdict must preserve all ordered diagnostics
and bind the exact JSON request. The brief projection must preserve
severity, code, byte range and message. A session must return exactly the
one-shot response before the next request is sent. A malformed response,
changed source, changed tool, timeout or wrong outcome invalidates the run.

`wall_ns` records monotonic elapsed nanoseconds for each pass. Cold calls
include process launch and completion. Session timings end at receipt of
the terminating LF and include launch for the first frame. Source creation,
token counting and validation are outside the timed interval. The paired
AILANG process reads a file while SEMAPRAX receives stdin. The numbers
include transport and scheduling. There is no elapsed-time pass threshold.
Cold medians for the nine common successes use the first nine entries from
each pass and tool. Warm medians omit entry zero and use entries 1–8.
Never include the three SEMAPRAX refusals as successful checks.

`input` prices one session frame including LF. `cold_input` excludes that
framing LF. `brief_input` and `ailang_input` count raw source bytes. Output
costs include all response bytes including LF. `batch` measures one array
of fifteen independent sources. Counts are sums over separate messages.
No model prompt template, cache discount or model bill is inferred.

`source_exchange.py` runs the nine common successes again. It checks the
original and compact SEMAPRAX source together and requires equal semantic
revisions, agreement with the previous standalone checks and identical
clean brief responses. It measures AILANG on the original paired files.
For the whitespace control, a fixture-only renderer removes spaces
between known punctuation tokens in the generated AILANG sources. It
rejects arbitrary input and requires the same token sequence and exact
checker response. This is a measurement control for a small grammar.
It is unsuitable for general source editing.

The original AILANG fixture exports a predicate. SEMAPRAX also has an
executable `main`. The `executable_ailang` and `executable_ailang_compact`
rows add an integer-returning entry point matching SEMAPRAX's.
The driver executes both original and compact forms on both interpreters
and requires the same integer output. A reversed comparison and a false
conjunct at size 4 exercise the other outcome. The common run output is
priced separately in `run_reply`. The source-plus-check costs count one
source submission and one check reply.

Local SEMAPRAX preprocessing time includes launching the compressor and
checking its result internally. It excludes the separate validation calls.
The fixture renderer for AILANG performs no corresponding compiler work
itself. The optional reusable SEMAPRAX instruction is counted separately.

## Current long-chain mode

Add `--long-chains` to either driver to require all twelve paired fixtures
succeed, including depth 128, 129 and 160. The receipt includes
`"mode": "long-chains"`; the default retains the historical nine-success
comparison. The original reference remains pinned: its accepted footer and
AILANG replies are still required. For the three historical refusals, the
current full reply must succeed and match a fresh standalone check exactly.
All warning and failure controls and session comparisons remain in force.
The source exchange executes original and compact forms for all twelve pairs,
including the inverted controls at size 4. Generate new receipts separately;
these runs do not update the historical observations.

See [current checks](current.json) and [current executable comparisons](current-exchange.json)
for the twelve-case run with `--long-chains`. Use the earlier compiler for
the default historical nine-success trial. The [eighth review](../../../../docs/AILANG-EIGHTH-REVIEW.md)
discusses the changed denominator.
