# Independent repair attempts against the original (#3207)

Use Python 3.11 or later with [offline tiktoken 0.12.0](../ailang/README.md#local-setup),
a trusted local compiler and an existing private scratch directory. Supply absolute
paths. Reuse an existing [cold handoff](cold_handoff.py) receipt from the same
compiler and scripts, or create it once with the first command.

```sh
t=benchmarks/cross-language-v1/landscape
python3 -IB "$t/cold_handoff.py" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/cold.json"
python3 -IB "$t/independent_retry.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --baseline "$SCRATCH/cold.json" > "$SCRATCH/retry.json"
```

The [driver](independent_retry.py) changes the [whole-file submission rule](README.md#repairing-an-effectful-program-3202).
The receiver keeps an immutable UTF-8 copy of the initial file for both attempts.
The initial raw map includes instructions and its SHA-256 digest in the handoff.
Each run request carries that digest again with byte edits against the original.
The [codec](../../../scripts/check_edits/attempt.py) only reconstructs bytes.
The benchmark itself runs the two known candidates per fixture. It prepares the
correction only after observing the failed postcondition in `receipt.fee`.
The final answer is still the entire accepted raw file map.

For 1, 16 and 32 arithmetic functions, compare six compact JSON messages per
route, including both complete replies. The two full-file routes combine
instruction and initial file in one frame as in #3206. The driver recounts
every frame, checks exact reconstructed bytes and matches all frame hashes,
exit codes and streams against the saved replay. Negative `savings_vs` entries
mean the independent route cost more. `retained_bytes` counts original source
only. It excludes process memory, metadata and working copies. The study
excludes local codec calls and provider framing. Scripted edits measure
transport cost only. They assume the sender can supply correct byte offsets.
