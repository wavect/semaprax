# Self-contained scalar file packets

The [direct model trial](direct/README.md) separately measures fresh
packet generation, including provider usage, alongside both full-file
formats. The results below measure offline transfer of saved answers.

The two [saved SEMAPRAX answers](../file-spx.json) expand byte for byte
from 1,391 bytes of packets. Each answer contains four projects.
All eight passed three public, five held-out and 32 extra inputs apiece.
Each packet includes the complete helper in `compose`.

## What crossed the wire

The [receipt](results.json) counts each UTF-8 answer separately, without
adding a trailing newline. Columns give bytes and ordinary token counts
for two cached tokenizers.

| Model | Representation | Bytes | cl100k_base | o200k_base |
| --- | --- | ---: | ---: | ---: |
| Haiku | SEMAPRAX files | 997 | 356 | 356 |
| Haiku | SEMAPRAX packet | 690 | 222 | 223 |
| Haiku | AILANG files | 768 | 260 | 260 |
| Sonnet | SEMAPRAX files | 1,008 | 360 | 360 |
| Sonnet | SEMAPRAX packet | 701 | 226 | 227 |
| Sonnet | AILANG files | 754 | 257 | 257 |
| Both | SEMAPRAX files | 2,005 | 716 | 716 |
| Both | SEMAPRAX packets | 1,391 | 448 | 450 |
| Both | AILANG files | 1,522 | 517 | 517 |

This offline transformation saved 37.2–37.4% of tokens against the original
SEMAPRAX answers and 13.0–13.3% against the [AILANG answers](../file-ailang.json).
Only SEMAPRAX received a compact encoding. AILANG execution evidence remains
in the [original trial](../README.md). These counts measure answer transfer
alone. They exclude instructions, prompts, reasoning and provider overhead.
No model generated a packet in this replay. The original provider totals
still stand, and the sample cannot establish generation quality or cost.

## Format

[codec.py](codec.py) works independently of the compiler and task bank.
For example, this is a complete single-file packet for the codec.

```json
["i64v1","calculator.ops",{"another":[["legacy.offset","adjust","initial delta","initial + delta"],["example.start","start","","adjust(2, 3)"]]}]
```

The version fixes all parameter and return types to `i64`. The second
field gives the module shared by independent projects. The third maps
labels to nonempty ordered declaration lists. Each declaration carries
the full stable ID, function name, space-separated parameter names
(empty for zero arguments) and a single printable ASCII body line.
Names use ASCII letters, digits and underscores, with no leading digit.
Modules and IDs allow dotted names. The decoder supplies canonical
punctuation, indentation, blank lines and one final LF. Packing compares
the reconstructed source strings to the originals and refuses any drift.
JSON envelope whitespace is normalized. Input and expanded JSON each
have a 65,536-byte cap and each expanded file an 8,192-byte cap.

## Checked transfer

Use [packet.py](packet.py) for the four validation projects. It checks
the entire expanded answer through [prepare.py](../prepare.py) in raw
mode, including the permitted declarations, body vocabulary, trusted
compiler fingerprint and public vectors. The codec alone only validates
structure. The example above exercises the independent codec and falls
outside the four-project CLI.

From this directory set `SPX` to an absolute trusted compiler path and
`SCRATCH` to a private absolute scratch directory. Export both. The
first command sends a packet and the second returns a checked bundle.
Replace `prepare` with `unpack` to recover ordinary file JSON.

```sh
jq -jr '.rows[0].answer' ../file-spx.json |
  python3 -I -B packet.py pack --compiler "$SPX" --scratch "$SCRATCH" |
  python3 -I -B packet.py prepare --compiler "$SPX" --scratch "$SCRATCH"
```

Bundle `input_sha256` binds the expanded file JSON. The receipt separately
binds the packet. Refusals exit 2 with empty stdout. The caller controls
publication. The original file and expression interfaces remain available.

## Replay

Run each command separately. Measurement requires tiktoken 0.12.0 with
both encodings already in its cache. A cache miss fails offline.
Each run pins the original trial and checks its collection, prompts, banks
and per-file digests. Both AILANG engines must have passed every phase
for each matching model and file in the saved trial.
Verification compares the entire receipt including host, compiler,
bank, prompt and implementation fingerprints. Omit `--verify results.json`
to generate a local receipt with a different compiler.

```sh
python3 -I -B test_packet.py -v
python3 -I -B measure.py --compiler "$SPX" --scratch "$SCRATCH" --verify results.json
```

Replay requires exact recovery, all three execution phases and smaller
packets in every metric for each model. It also checks empty stdout for
an incomplete task set, an unknown version, oversized input, a missing
helper and a wrong result in the final project.
