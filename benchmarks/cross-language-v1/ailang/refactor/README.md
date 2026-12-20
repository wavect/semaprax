# Cross-file refactoring over stdio

Use the [local inputs](../README.md#local-setup) and [fixture definitions](../modules/measure.py).
The local captures used the previous compiler from revision `27a5f3474`
with the Python editor at `c8812c6d9` and AILANG v1.1.0 on darwin/arm64.
Its compiler hash matches the [previous experiment](../modules/local.json).
This exercises the explicit `direct` profile. It does not test the new
`moduleReview` compiler code. See [review XV](../../../../docs/AILANG-FIFTEENTH-REVIEW.md).

Supply absolute paths, an existing private SSD scratch directory with
no `editor-stdio` child, Python with tiktoken 0.12.0 and both vocabularies
cached. Run each command separately in a sandbox denying network and user
home access, with writes limited to scratch. The scripts provide no sandbox.

```sh
D=benchmarks/cross-language-v1/ailang/refactor
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SSD_TMP" > "$SSD_TMP/first.json"
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SSD_TMP" > "$SSD_TMP/second.json"
"$PYTHON" -I -B -m unittest discover -s "$D"
```

The [retained capture](local.json) and [repeat](replay.json) each contain
two rotated rounds per case, full frame charges, response status and
source and executable digests. Both servers receive a two-file project with
two uses of an imported function. The third case adds 32 unrelated provider
functions on SEMAPRAX. AILANG receives saved files and SEMAPRAX receives
only editor buffers. The driver deliberately probes all three requests even
if the server does not advertise them. Error replies count as traffic.

The driver applies the versioned text edits to the original bytes in memory
and requires the independent final fixture. It checks both CLI forms against
that result and measures the complete LF-terminated JSON input and output.
Flags and internal verifier traffic are outside the CLI payload comparison.
Transport totals include LSP framing in both directions. Reuse the same path
for both captures. A different host path can change charges and hashes.

The tests read the committed receipts. They reconstruct the function ranges
and semantic token tuples, replay both edit encodings, recompute medians and
totals and reject edited evidence. Across captures, only `raw_ns` and
`median_ns` in each case may differ on the same host.
