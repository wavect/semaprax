# Reproduce call navigation and highlighting

Use the [local inputs](../README.md#local-setup), the pinned AILANG v1.1.0
release, and Python with tiktoken 0.12.0 and both cached vocabularies.
Supply absolute executable paths and a private existing SSD scratch root.
Run one command at a time inside a host sandbox that denies network access
and restricts writes to scratch. The scripts do not provide isolation.

From the repository root, extract the trusted prior server into a fresh
directory. The startup comparison executes that code.

```sh
D=benchmarks/cross-language-v1/ailang/navigation
mkdir "$SSD_TMP/previous"
git archive 98b3bce95b8fc782bef96b6b129145ba26ad031e \
  scripts/editor_lsp scripts/check_edits/resident.py |
  tar -x -C "$SSD_TMP/previous"

"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SSD_TMP" > "$SSD_TMP/navigation.json"
"$PYTHON" -I -B "$D/startup.py" --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SSD_TMP" --previous "$SSD_TMP/previous" > "$SSD_TMP/launch.json"
"$PYTHON" -I -B "$D/costs.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/calls.json"
"$PYTHON" -I -B "$D/tokens.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/highlights.json"
"$PYTHON" -I -B -m unittest discover -s "$D"
```

Repeat with fresh output filenames under the same root. The `editor-stdio`
child must be absent at entry. Client paths affect frame digests and prices.
The recorded observations retain hashes and redact the absolute URIs.

- [Navigation](local.json) and its [repeat](replay.json) each cover four
  alternating passes per server. `definition` starts at the first call.
  `references` starts on the declaration. `from_call` and `uses_only`
  start at the first call and differ only in declaration inclusion.
  All requests repeat once in the same order. Only the first definition
  starts without any prior navigation on that state. Compare results with
  two fresh processes per language opened directly on the renamed text.
- [Launch](startup.json) and [repeat](startup-replay.json) reuse the
  [review XII driver](../outline/startup.py) with the [review XII server
  files](previous.json) as baseline. Every implementation uses the same
  current compiler. Compare all 32 notifications and retain nanosecond
  observations and paired process totals.
- [Compact calls](costs.json) and [token updates](tokens.json) are
  SEMAPRAX-only measurements. Each repeated byte for byte. Compact costs
  include LF. Each LSP frame is charged separately including the header.
  The token comparison includes both directions.
- [Evidence tests](test_evidence.py) recompute locations, traffic totals,
  query ordering, source identities, medians, delta reconstruction and
  agreement between independent runs. They check retained observations
  offline. Tool digests identify the builds and scripts used for capture.

See [review XIII](../../../../docs/AILANG-THIRTEENTH-REVIEW.md) for the
interpretation, scope and tradeoffs.
