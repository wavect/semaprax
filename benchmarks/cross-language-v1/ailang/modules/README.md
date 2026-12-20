# Reproduce the two-module editor comparison

Read the [analysis](../../../../docs/AILANG-FOURTEENTH-REVIEW.md) and
[local setup](../README.md#local-setup). Use the pinned darwin/arm64
AILANG v1.1.0 release, a local SEMAPRAX compiler, and Python with tiktoken
0.12.0 and both vocabularies cached. Supply absolute paths. Use a private
SSD scratch directory. The scripts execute both servers and the previous
editor code. Run them sequentially in a host sandbox with network disabled,
home reads denied and writes confined to scratch. They provide no OS sandbox.

From the repository root, prepare the previous server once. Check its
[manifest](previous.json) before execution. Use the same scratch path for
both captures because file URIs affect message sizes and hashes. The
`editor-stdio` child must be absent at the start of each command.

```sh
D=benchmarks/cross-language-v1/ailang/modules
mkdir "$SSD_TMP/previous"
git archive 8c9b4a5561b6ab06a45536428b372a0430bcac92 \
  scripts/editor_lsp scripts/check_edits/resident.py |
  tar -x -C "$SSD_TMP/previous"

for run in 1 2
do
  "$PYTHON" -I -B "$D/check_imports.py" --ailang "$AILANG" \
    --scratch "$SSD_TMP" > "$SSD_TMP/imports-$run.json" || exit 1
  "$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --ailang "$AILANG" \
    --scratch "$SSD_TMP" > "$SSD_TMP/navigation-$run.json" || exit 1
  "$PYTHON" -I -B "$D/costs.py" --compiler "$SPX" \
    --scratch "$SSD_TMP" > "$SSD_TMP/costs-$run.json" || exit 1
  "$PYTHON" -I -B "$D/startup.py" --compiler "$SPX" --ailang "$AILANG" \
    --scratch "$SSD_TMP" --previous "$SSD_TMP/previous" \
    > "$SSD_TMP/startup-$run.json" || exit 1
done
"$PYTHON" -I -B -m unittest discover -s "$D"
```

- [Import controls](imports.json) use separate working directories to
  check both AILANG clients with and without their providers.
- [Navigation](local.json) and [replay](replay.json) retain raw wall
  samples, sanitized locations, omissions, unexpected sites, diagnostics,
  message hashes, sizes and token charges for both directions. Each capture
  alternates server order and reverses the order of histories over four rounds.
  In `edited`, AILANG saves each change with text. In `unsaved` its files
  stay at the original state. SEMAPRAX uses unsaved text throughout.
  The `short` control changes only SEMAPRAX document keys. Timings are local.
- [Compact context](costs.json) counts the LF-terminated module input,
  full compiler reply and selected response separately. CLI arguments
  and internal process startup are outside those payloads.
- [Startup](startup.json) and [replay](startup-replay.json) use 32
  standalone snapshots and a common current compiler. The previous
  implementation is the Python editor at the pinned revision.
- [Evidence tests](test_evidence.py) read the retained files. They check
  replay, reconstruct short-URI location packets, compare source digests
  and timing medians, and reject mutated observations. The live drivers
  independently enforce fixture and tool bindings.

Both import runs and both cost runs were byte-identical on the capture
host. Receipts omit raw machine paths. Different build paths, Python versions
or scratch URI lengths can change artifact digests and transport charges.
