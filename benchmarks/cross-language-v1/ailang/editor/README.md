# Resident editor feedback

Use the [local setup](../README.md#local-setup), including the exact offline
tokenizers, trusted release executable and network-denying sandbox. Use
absolute paths. Run the following separately from the repository root.
`$SSD_TMP/editor-stdio` must be absent. The driver creates this private
directory exclusively to keep URIs stable, then removes it and the
AILANG cache it contains.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/editor
python3 -I -B benchmarks/cross-language-v1/ailang/editor/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/editor.json"
python3 -I -B benchmarks/cross-language-v1/ailang/editor/verify.py
```

The verifier recomputes timing summaries for [both](local.json)
[runs](replay.json) and checks exact non-timing agreement. Pass
`--replay "$SSD_TMP/editor.json"` for an exact local reproduction.
Different roots, executable builds and Python interpreters change the pins
or wire bytes. The URI includes the scratch path. Outputs retain its digest
and costs. The short-path control replaces the temporary directory in JSON
bodies after the run. Only the original framed counts describe traffic.

## Four variants, one sequence

Each process initializes once, opens the first of the 32
[prior states](../feedback/local.json) and changes it 31 times. AILANG receives
a complete change and a save. The primary run includes the advertised save
text. The second omits that duplicate text. The input file is refreshed
before measuring each AILANG update. SEMAPRAX keeps the initial file unchanged
and checks unsaved replacements or four descending range edits per update.
Each variant must reproduce the exact notifications of its counterpart.
Every SEMAPRAX publication must match the standalone compiler, including
the compact projection. AILANG errors must identify the corresponding
function and type mismatch. The only permitted stderr is the exact AILANG
temporary-path module warning. The receipt records its size and digest.

Four passes rotate the four variants. First latency includes process launch
and initialization. Warm latency is the median of 124 subsequent intervals
across the passes, from the first request write to the entire diagnostic
notification. Each pass waits for each reply. Wall time through teardown
includes disk checks, writes and validation. The cumulative interval sum
excludes this work between responses. Request and response tokens are
counted per complete frame. The compact projection measures a separate
caller boundary. No vocabulary is needed by either language server.

## Startup control

The [startup experiment](startup.json) alternates two explicitly provisioned
servers six times apiece. The baseline uses the first implementation and
`-I -B`. The current version uses `-I -S -B`, lazy editor imports and
`--prewarm`. Compare the combined configuration. The other 31 responses per
run must also match. Provision the earlier tracked files into a fresh private
directory on the SSD before invoking the driver. Its [pins](baseline.json)
are checked before execution.

```sh
prior=ceb6cca72c5d97aba39e23eefda677fb75a1c684
base=$(mktemp -d "$SSD_TMP/baseline.XXXXXX")
git archive "$prior" scripts/editor_lsp scripts/check_edits/resident.py | tar -xf - -C "$base"
python3 -I -B benchmarks/cross-language-v1/ailang/editor/startup.py \
  --compiler "$SPX" --previous "$base/scripts/editor_lsp/server.py" \
  --scratch "$SSD_TMP" > "$SSD_TMP/startup.json"
```
