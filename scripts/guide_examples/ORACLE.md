# Check values returned by embedded guide examples

This opt-in [oracle](oracle.py) runs a fixed selection from the compiler's
[quick reference](../../docs/AGENT-QUICK-REFERENCE.md). Existing
[search and context](README.md) commands keep their read-only discovery
behavior. The oracle uses the [reference
interpreter](../../docs/INTERPRETER-V1.md) for a pure, zero-argument
`app.main`. It grants no program I/O capabilities and performs no target
build or target execution.

Use Python 3.11 or newer, a trusted absolute compiler path in `SPX` and
an existing private scratch directory in `TMPDIR`. Run each step separately.

```sh
tool=scripts/guide_examples/oracle.py
python3 -I -B "$tool" --compiler "$SPX" --scratch "$TMPDIR" --all > "$TMPDIR/oracle.json"
python3 -I -B "$tool" --compiler "$SPX" --scratch "$TMPDIR" --all --verify "$TMPDIR/oracle.json"
python3 -I -B "$tool" --compiler "$SPX" --scratch "$TMPDIR" --case recursion --case tally
python3 -I -B -m unittest discover -s scripts/guide_examples -p test_oracle.py -v
```

Export `SPX` for the live tests. Use `--all` for every pinned example or
repeat `--case` for a nonempty ordered subset. Unknown or absent selections
are argument errors (exit 2). Duplicate names, missing results, mismatched
values, stale input and replay drift refuse with exit 1 and empty stdout.
Only complete success returns a receipt and exits 0.

| Name | Expected i64 | Independent expectation |
| --- | ---: | --- |
| hello | 42 | Constant function |
| convert | 25 | Ten divided by four, then multiplied by ten |
| recursion | 55 | Sum of integers from 1 to 10 |
| data | 30 | The updated point gives area 2 × 10, the bumped counter adds 2, and the optional value and quotient add 4 each |
| rules | 2 | Doing is open and used seats were updated to two |
| static_text | 3 | UTF-8 bytes for é plus the embedded zero |
| buffer | 0 | Both writes preserve the two-byte length |
| buffer_loop | 0 | Three updates preserve the three-byte length |
| tally | 2 | The most frequent word in “b a c a” is a |
| constructor | 42 | Two elements satisfy the length branch |
| vec | 42 | 10 plus 32, with the first item added and subtracted |

The oracle pins the entire embedded guide, each fence's position and exact
extracted source. Updating the guide requires reviewing these pins and
expectations. Only selected positive examples run. Each source goes into
private scratch for a fresh compiler check and interpretation. The expected
wire is built independently from the checked revision, source digest, fixed
function, expected value and a positive observed step count within the
one-million-step budget. Every byte including the envelope digest, limits,
fuel record, nonclaims and final LF must match.

The `semaprax.guide-oracle.v1` receipt binds compiler and driver digests,
guide identity, requested order, exact sources, values, steps and interpreter
reply hashes. Replay reruns the requested cases and compares the complete
receipt. It accepts no commands or paths from saved results. The guide limit
is 2 MiB, each check or interpreter reply is limited to 65,536 bytes, and the
receipt is limited to 8,192 bytes. Each invocation has a 60-second timeout.

This evidence trusts the compiler, scripts and filesystem. It covers the
listed return values only. For example, the buffer cases test length and
do not inspect byte contents. Diagnostic lessons, effectful programs,
and other unlisted examples remain outside this selection.
