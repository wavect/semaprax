# Replay a prepared slot packet offline

`replay_slots.py` expands one saved packet from the existing
`--session --prepared --slots --packet` protocol. Save the exact LF-terminated
setup request, ready response, use confirmation and slot frame, together with
the packet line. Supply a trusted engine pin independently. For v7 also supply
the same separately trusted Go pattern compiler and its pin.

```sh
python3 -I -B scripts/json_schema/replay_slots.py \
  --engine-pin "$ENGINE_PIN" --setup "$SETUP" --ready "$READY" \
  --use "$USE" --frame "$FRAME" < "$PACKET" > "$EXPANDED"
```

All four saved paths must be absolute regular files; each contains exactly one
LF-terminated protocol line. The command rebuilds every schema's plan and
binding under the selected v6 or v7 profile. It requires the complete `ready`
list and `use` list to equal the reconstructed, unique bindings in setup order.
It then decodes the frame through the live slot parser, preserving the original
UTF-8 document text or base64-decoded bytes, and expands the packet against
those ordered inputs. Any mismatch, malformed input, unsupported schema, tool
drift or oversized output fails with exit 2 and no stdout. Keep the schema,
frame and packet bytes with the engine pin: this is correspondence evidence,
not authentication of the sender or proof that validation ran correctly.

No validation engine is started by this command. The optional v7 mode invokes
the explicitly supplied, separately pinned pattern compiler when rebuilding
pattern tables; v6 does not launch a child process. The host, source helpers
and any v7 compiler remain trusted. As with ordinary packet replay, it does
not grant permission to execute a validator or publish a result elsewhere.

For a focused local byte comparison, the following creates a **new** directory
and writes matching `ordinary.jsonl`, `setup.jsonl`, `ready.jsonl`, `use.jsonl`
and `slot.jsonl` fixtures. The report charges setup, ready and use once, then
128 slot frames, against 128 ordinary full requests. Both frame forms are
parsed and required to represent identical schema/document byte pairs.

```sh
python3 -I -B scripts/json_schema/slot_replay_measure.py \
  --engine-pin "$ENGINE_PIN" --output-dir "$SCRATCH/slot-measure"
```

This is a deterministic byte-count projection, not a timed engine comparison.
It excludes validation responses and execution. Tokenizers can be run
separately on those saved exact files; no tokenizer or network access is used
by the fixture generator.

Run the focused tests with Python 3.11 or newer:

```sh
python3 -I -B scripts/json_schema/test_replay_slots.py
```

Set absolute `ENGINE` and `ENGINE_PIN` to exercise live v6 slot packets against
expanded output. Also set absolute `RE2_COMPILER` and `RE2_PIN` for the live v7
case. Those tests start only the explicitly supplied engine and, for v7, the
explicitly supplied compiler. Without the relevant tools the live case is
skipped.
