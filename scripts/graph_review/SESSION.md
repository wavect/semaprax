# Local repeated preview session

`preview_session.py` holds one exact baseline in one process. It caches the
baseline snapshot only when its proof status is `proved`; incomplete and
refuted baselines are rechecked for each request. Every candidate is compiled and checked. By default all candidate proofs run again. Reports have the same bytes and decisions as
`preview_edit.py`; compact responses still identify the full receipt. This is
local proof evidence, not authority to apply or publish anything.

The host supplies a trusted compiler, source and Python environment, and an
absolute private scratch directory on the SSD. The process reads newline
JSON arrays. Encode each line as compact UTF-8 with sorted object keys, no
extra spaces, literal Unicode and one LF. Duplicate keys, partial lines and
noncanonical encoding end the stream with exit 2. The fields in order are

```text
["spx.preview-session.v1", version, packet, compact, max_bytes, prior]
```

The `packet` field accepts the JSON array produced by `edit_packet.py pack`,
including [multi-edit and anchored packets](MULTI_EDIT.md). The same
decoder checks ordinary, incremental and graph-batched previews. A batch
can mix all three wire schemas. Every candidate starts from the original
source. Malformed batches consume request budget but commit no version,
proof cache update or partial response. The packet's baseline
must match the initial file. Versions are strictly increasing integers from 0 through 2⁵³ − 1.
`compact` is a boolean, `max_bytes` bounds the encoded report, and `prior`
is null or the full report object. A non-null prior forces a fresh check of
both sides and compares the full receipt byte for byte. The response is
`["spx.preview-session.v1", version, exit_code, report]`. Exit decisions
match [PREVIEW.md](PREVIEW.md). Malformed, stale, oversized or drifted
requests terminate the process with a refusal on stderr. At most 128 requests
are accepted. The session does not update the baseline, write source or apply
an edit. Source and tool identities are checked before and after each request;
edit-and-restore races are outside this local filesystem check.

```sh
"$PYTHON" -I -B scripts/graph_review/preview_session.py \
  --compiler "$SPX" --scratch "$SCRATCH" --profile body --before "$BEFORE"
```

For in-process callers, import `preview_session` and `edit_packet` from this
directory. Construct `Session(compiler, before, profile, scratch)` with
`Path` arguments, then call `session.preview(edit_packet.pack(old, new),
version, compact=False, max_bytes=..., prior=None)`. It returns `(exit_code,
report_bytes)`. The optional `max_requests` constructor argument can lower
the 128-request bound. Sessions are single-threaded; do not share one across
concurrent calls. Scratch must be private because temporary files contain the
source. The process does not share solver state. Opt into [incremental body checks](INCREMENTAL.md) to reuse proved rows. The [editor protocol](../../docs/VSCODE-SAVED-SOURCE-ADAPTER-V1.md#optional-persistent-proof-worker) has its own binary framing.
