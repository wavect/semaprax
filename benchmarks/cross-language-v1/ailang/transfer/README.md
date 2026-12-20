# Initial transfer and rename replay

Use the [local setup](../README.md#local-setup) including a host sandbox
and the two pinned offline vocabularies. Run one command at a time.

```sh
python3 -I -B -m unittest discover -s scripts/source_lines
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/transfer -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/transfer/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/transfer.json"
```

The [receipt](local.json) records the exact tools. Different local builds
will have different executable hashes. The four ordered rows match the
[previous histories](../rename/local.json) on each raw source, compiler
edit frame, resident plan, diagnostic response and SEMAPRAX full reply.
Each case checks a base, a simultaneous rename of three sites, a type error
and a repair. The driver requires exact candidate reconstruction and replays
each available raw, line-template and dictionary transport with the actual
checkers. SEMAPRAX checks both response modes, including the old local-file
client. AILANG receives reconstructed files through `check --json`. This
models the same external adapter for both languages.

Each tokenizer selects the cheapest complete [request](../../../../scripts/source_lines/README.md)
including the plan, LF, tag, digest and any packet metadata. Add the separate
reply token counts to obtain the total. The previous measure charged the raw
base and resident plan separately. The comparison uses SEMAPRAX brief replies
and AILANG JSON. The full replies remain in the receipt for inspection. Neither
local compiler IPC, tokenizer CPU time, vocabulary provisioning, chat wrappers
nor an explanation of the protocol enters the model-facing count.

The [manifest](examples.json) pins all 34 top-level `examples/*.spx` files at
the start of the review. The separate `examples` results compare standalone
raw file bytes with complete packets, without plans, client tags or replies.
Each candidate must decode to the exact original bytes. These are source
transport observations only. They make no claim about compiling these examples
or about model comprehension of encoded text.
