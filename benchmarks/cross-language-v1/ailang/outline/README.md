# Reproduce the declaration and launch measurements

Use the [local setup](../README.md#local-setup), the pinned AILANG release
and Python with tiktoken 0.12.0 and the two cached reference vocabularies.
Supply an absolute private SSD scratch directory and trusted tool paths.
Run each trial separately inside a network-denied sandbox with writes
restricted to scratch. The drivers do not provide OS isolation.

From the repository root, prepare a new directory containing the previous
server files. The startup driver executes code from that directory. Use a
trusted archive, keep it private and do not overlay an existing checkout.

```sh
mkdir "$SSD_TMP/previous"
git archive 1c01243ea3963fec077919ad7c83bc27b3d09bf1 \
  scripts/editor_lsp scripts/check_edits/resident.py |
  tar -x -C "$SSD_TMP/previous"
D=benchmarks/cross-language-v1/ailang/outline
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SSD_TMP" > "$SSD_TMP/outline.json"
"$PYTHON" -I -B "$D/startup.py" --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SSD_TMP" --previous "$SSD_TMP/previous" > "$SSD_TMP/startup.json"
"$PYTHON" -I -B -m unittest discover -s "$D"
```

Repeat with fresh output names under the same scratch root. Each driver
owns a temporary `editor-stdio` child and requires it to be absent on entry.
Paths affect request bytes and digests. The outline driver retains response
frames, request hashes and both token counts without publishing client URIs.
It checks the observed v1.1.0 symbol set and range discrepancy explicitly.
Review a changed upstream result before moving that pin.

[Local](local.json) and [replay](replay.json) each contain four alternating
passes per language. The first request follows a clean diagnostic response.
The immediate repeat uses the same open buffer and a new request ID.
Changing `score` to `estimate` and its call begins the second pair. Timings
span sending a request through parsing its response, excluding startup and
checking. End-to-end totals include initialization, input, diagnostics,
queries and shutdown. Timing data is in nanoseconds. Token totals sum each
framed packet independently. Compact costs count the complete LF-terminated
alternative responses. These are different client contracts.

[Launch](startup.json) and [launch repeat](startup-replay.json) each
include the [previous editor workload](../editor/README.md) plus six
alternating pairs with the [pinned prior server](previous.json). Both
versions use the same current compiler and prewarm flag. The scripts compare
all 32 diagnostic response frames, allowing different advertised capabilities.
The URI, Python, compiler, host, disk caches and scheduling affect results.
See the [review](../../../../docs/AILANG-TWELFTH-REVIEW.md) for scope.
