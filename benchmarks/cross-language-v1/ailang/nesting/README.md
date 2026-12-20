# Separating width, depth and process startup

`measure.py` generates twelve small pairs with 4, 64, 127, 128, 129 or 160
siblings or terms. The width case passes separate comparisons to a function.
The depth case uses a left-associated conjunction of true literals. The
SEMAPRAX module adds persistent identities and a main entry. These are
matched source shapes, with different language scaffolding. They do not
replicate the large concatenations or records in
[AILANG #2361](https://github.com/sunholo-data/ailang/issues/2361).

Use Python 3.11 or newer, the pinned AILANG v1.1.0 executable, a pre-change
SEMAPRAX development executable from `c4f71721b` and a development executable
from the updated branch. Keep each build in its own worktree. Supply absolute
paths, an existing private scratch directory and trusted tool binaries. Run
offline in a host sandbox. The script supplies individual temporary directories,
an isolated HOME and a 15-second child timeout. Those controls alone do not
confine a compiler.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/nesting -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/nesting/measure.py \
  --compiler "$SPX" --previous "$PREVIOUS_SPX" --ailang "$AILANG" \
  --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/nesting.json"
```

The [local receipt](local.json) records two new processes per lane and
fixture, reversing lane order on the second repetition. A failure, unexpected
diagnostic, changed source, different response, duplicate key or changed tool
invalidates the run. The old compiler should refuse widths 129 and 160.
Both SEMAPRAX binaries should refuse conjunctions of 128 or more terms in
this function body with `SPX-P207`. AILANG should accept every fixture.
Revisit these expectations when changing the compilers.

The batch lane sends the same twelve SEMAPRAX sources in one JSON array
twice. The script checks source order, digest, exit and each row against
its independent process response. It reserializes compact UTF-8 JSON with
the original key order and LF before checking the response digest.
Individual byte counts exclude filenames and argv. The batch includes the
JSON wrapper and item identities. Elapsed nanoseconds include process startup
and the Python wait, exclude fixture creation and validation and vary by run.
The two samples describe this local setup only. Compare the same binary to
itself to estimate initialization savings. Do not rank release performance
against a development build, or count early rejection as faster verification.
