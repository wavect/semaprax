# Check edit exchange

This standalone measurement compares full source resubmission with a
client-held, digest-bound edit stream for two paired programs: a tiny program
and one with 32 additional declarations. Each sequence starts valid, introduces
a return-type error, recovers, and changes the returned value. Both checkers
must accept and reject the corresponding states. SEMAPRAX's live
`--edits-json` replies must equal independently obtained `--brief-json`
replies byte for byte, including the diagnostic and its recovery.

Each edit identifies the exact previous UTF-8 bytes with SHA-256, including
the source that produced the error. Positions are half-open byte offsets.
AILANG receives each reconstructed full file through its actual `check
--json` command; its edit frames are a client-side accounting control, not an
AILANG edit API. Every source and reply is checked, and changed files, stale
patches and inconsistent replies invalidate the run.

Use trusted absolute binary paths, an existing private SSD scratch directory,
Python 3.11+, `tiktoken==0.12.0` and both prepopulated vocabularies. Use a host
sandbox denying network and home access; scratch HOME and timeouts alone do
not provide confinement.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/edits -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/edits/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/edits.json"
```

Each row reports individual request and reply byte counts and both tokenizer
counts. Full requests count raw source bytes; edit requests count the actual
JSON array, digest and terminating LF, including the initial source frame.
Sum individual messages for a sequence total; token counts are per message.
A patch can cost more than a short source. This control does not measure
runtime or establish a runtime ranking, semantic equivalence, or a model bill.

## Choose a transport for known snapshots

[The local client](client.py) accepts a JSON array of 1–64 source strings
on stdin. The input and total UTF-8 source are each capped at 1 MiB and
individual buffers at 32 KiB. Supply an absolute compiler path and a private
scratch directory. It uses the repository's offline tokenizer pins and
refuses unavailable or changed vocabulary. Select `cl100k_base` or the
default `o200k_base`.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/edits/client.py \
  --compiler "$SPX" --scratch "$SSD_TMP" --tokenizer o200k_base \
  < "$SSD_TMP/snapshots.json"
```

The client keeps the longest common prefix and then suffix on Unicode scalar
boundaries. It prices one exact replacement per transition against independent
raw submissions. It picks a stream only if all its request frames together
cost fewer tokens. Ties use individual checks. The whole sequence must already
be available locally. This choice minimizes the two candidate request totals,
without estimating process startup or performing incremental type inference.

Each output line is a [brief response](../../../../docs/DIAGNOSTIC-WRITER-V1.md#choose-a-check-reply).
The client collects up to 16 MiB of complete replies before emitting them.
Each invocation of the trusted compiler has a 15-second timeout. Exit 0 means
all sources checked, 1 means at least one source failed, and 2 means refusal.
No client command edits files or applies a change to an editor.

[The recorded exchanges](local.json) count the tool-facing input and replies.
They exclude the local snapshot array, client startup and tokenization. AILANG's
`brief` label in the selection refers to a full source file and its actual JSON
reply. Its `edits` alternative is a client-side accounting control. The driver
checks every reconstructed file with the real release.
