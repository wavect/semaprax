# Edit preview from scripts/graph_review

Use trusted absolute paths and private scratch.

```sh
"$PYTHON" -I -B edit_packet.py pack --multi --before "$OLD" --after "$NEW" > "$PACKET"
"$PYTHON" -I -B edit_packet.py preview --before "$OLD" --packet "$PACKET" \
  --compiler "$SPX" --scratch "$SCRATCH" --profile body --packed > "$REPLY"
```

Keep the preview exit code. 0 means clear, 3 refuted, 4 review, 2 refused.
None authorizes a write. Decode with
`"$PYTHON" -I -B preview_wire.py unpack < "$REPLY"`.
The compact reply's `full` is the SHA-256 digest of the complete report.
For changes that shift lines, replace `--multi` with
[`--anchored`](MULTI_EDIT.md#sparse-edits-across-line-shifts). A new reader
is required if the encoder chooses the shorter v2 packet.

For exact local replay keep the full report on the verifier host by running
preview without `--packed`. Add `--verify "$REPORT" --expect-full "$DIGEST"`
to the packed preview, using that `full` value. The verifier regenerates
and compares every byte. Keep all input and output paths distinct.
