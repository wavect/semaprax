# Call assistance over stdio

[Review XVI](../../../../docs/AILANG-SIXTEENTH-REVIEW.md) compares the
pinned AILANG v1.1.0 release with the SEMAPRAX adapter in its direct
module profile. Both see `compute(1, 2)` and a compatible `compare`.
AILANG uses one saved source file with local declarations. SEMAPRAX
uses two unsaved buffers and an explicit provider import. This measures
behavior at a call site. Setup traffic depends on the fixture and URI length.

Use absolute paths and an empty, private SSD scratch directory. Run each
command separately in an OS sandbox denying network and user home access,
allowing writes only to scratch. The driver itself does not install a
sandbox. Use a Python environment with tiktoken 0.12.0 and both vocabularies
cached on the SSD. Keep captures outside the driver's `editor-stdio` child.

```sh
D=benchmarks/cross-language-v1/ailang/assistance
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SSD_TMP" > "$SSD_TMP/first.json"
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SSD_TMP" > "$SSD_TMP/second.json"
"$PYTHON" -I -B -m unittest discover -s "$D"
```

Each [capture](local.json) and [repeat](replay.json) uses two rounds,
reversing language order. The driver checks all frame hashes within a
capture and requires the SEMAPRAX alias, provider ID, parameter labels,
active index, hint positions and replacement edit. AILANG capabilities and
status are recorded independently. An error is charged, never scored as a
successful answer. Compare JSON after deleting `raw_ns` and `median_ns`
from each case. Different absolute scratch paths change URI wire bytes.
The compiler hash matches [the direct compiler in review XIV](../modules/local.json).
A successful run does not exercise the newer `moduleReview` frame.

## Query two arguments

The following example uses the same ordered sources and positions as
the benchmark. Save just the JSON line with a single trailing LF to
`queries.json`. The binding includes that byte.

```json
{"modules":["module helper;\n@id(\"core.score\") fn score(left: i64, right: i64) -> i64 { left + right }\n","module probe;\nuse function @id(\"core.score\") from helper as compute;\n@id(\"app.compare\") fn compare(left: i64, right: i64) -> i64 { left + right }\n@id(\"app.main\") fn main() -> i64 { compute(1, 2) }\n"],"queries":[[1,189],[1,192]]}
```

```sh
"$PYTHON" -I -S -B scripts/editor_lsp/call_context.py \
  --compiler "$SPX" --scratch "$SSD_TMP" --max-bytes 4096 < queries.json
```

The [response](../../../../docs/EDITOR-CALL-SITES-V1.md#batched-argument-context)
ends in `[[0,0],[0,1]]`. Both queries reuse the first call and first
provider. The driver derives the expected response independently from the
fixture, compares every output byte, and charges each request and response
separately. Shell arguments, process startup and private compiler traffic
are outside these CLI totals.
