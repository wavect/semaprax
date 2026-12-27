# Local resident edit checking

## Whole-line marker preview

For an unsaved module with mistaken whole-line `#` comments, pass the
original bytes on stdin. Set `SPX` to an absolute, regular compiler path
and `TMPDIR` to a private absolute scratch directory. On Unix with
Python 3.11 or later run

```sh
python3 -I -B scripts/check_edits/markers.py --compiler "$SPX" --scratch "$TMPDIR" < input.spx
```

The client decodes [checked runs](../../docs/CANONICAL-COMMENTS-V1.md#whole-line-marker-runs),
reconstructs the bytes, compares both hashes, requires a fresh compiler
preview and checks the candidate again. Success prints a count and
warning total, for example `{"checked":12,"warnings":0}`. Append `--text`
to request the exact candidate instead. The summary alone cannot authorize
or reconstruct an edit. No proposal, drift, extra diagnostics or invalid
data return exit 1 with empty stdout. Each buffer is limited to 256 KiB,
the plan to 1 MiB. Inputs and document paths are never modified.

## One independent attempt

Keep the original UTF-8 snapshot for every retry. On Unix with Python
3.11 or later, pass its absolute regular-file path and one request.

```sh
python3 -IB scripts/check_edits/attempt.py --base "$BASE" < request.json
```

The request is `[digest,edits]` in compact UTF-8 JSON with no trailing
newline. Use the 64 lowercase SHA-256 hex digits of the exact original
bytes, without a prefix. To replace the first byte of `abc` with `z`,
encode the following array without the code block's final LF.

```json
["ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",[[0,1,"z"]]]
```

The Python API is `restore(base: bytes, request: bytes) -> bytes`.
Encode with `json.dumps([digest, edits], ensure_ascii=False, separators=(",", ":")).encode("utf-8")`.
Use one round of 1–128 edits under the range rules below. Every offset
refers to the original, including after a failed attempt. Both base and
candidate are capped at 256 KiB. The resident frame cap is 1 MiB per
frame, including JSON escaping and the restored `sha256:` prefix.

Exit 0 writes the exact candidate bytes to stdout. Invalid input or a
changed base on reread returns 2 with empty stdout. The API raises
`ValueError` on invalid input. Keep the base stable between reads.
The digest binds the snapshot but grants no authority. The receiver
never edits the base, compiles or runs the candidate. Check it separately.

### Send a corrected buffer

When you already have the exact candidate, submit it on stdin. Keep
`BASE` pointed at the same original snapshot for every independent retry.

```sh
python3 -IB scripts/check_edits/sender.py --base "$BASE" < candidate.spx > request.json
python3 -IB scripts/check_edits/attempt.py --base "$BASE" < request.json > restored.spx
```

`sender.request(base: bytes, candidate: bytes) -> bytes` trims the longest
common prefix and then the longest nonoverlapping suffix in Unicode
scalars. It converts the replacement range to original UTF-8 byte offsets.
If the LF counts match and at most 128 lines differ, it also trims one
range per changed line. CR, combining marks and final newlines are
preserved exactly. Both scans take linear time. The shorter complete
canonical JSON request wins, including escape and offset costs. Ties use
one span. Other possible edit sequences may be smaller.

The sender verifies the chosen request with `attempt.restore` and compares
the result byte for byte before returning. The CLI uses the receiver's
absolute regular-file reader, refuses a final symlink and rereads the base
before writing stdout. Unchanged buffers, invalid UTF-8, source or frame
overflow, replay failure and detected drift return 2 with empty stdout.
The same stability assumptions and size limits apply as for the receiver.
Neither tool writes a source file. A short correction can cost more bytes
than sending the whole candidate. Wire size measures neither editing effort
nor tokens or monetary cost.

### Wire measurements

These are complete compact JSON `["run",payload]` frames in bytes. For the
[retry fixtures](../../benchmarks/cross-language-v1/landscape/independent_retry.py)
both `x - 1` and `x + 1` have the stated cost **per attempt** against the
same original `x`. The manual edit replaces the entire expression. The
sender retains the shared `x` and inserts the remaining four bytes. The
tiny control uses the `abc` to `zbc` edit above.

| Original bytes | Whole file as `{"app":text}` | Manual edit | Sender |
| ---: | ---: | ---: | ---: |
| 282 | 327 | 96 | 95 |
| 2,217 | 2,412 | 98 | 97 |
| 4,313 | 4,668 | 98 | 97 |
| 3 | 21 | 88 | 88 |

The digest dominates the tiny case. The counts exclude the initial
handoff, replies, final file, and local input to the sender.

## Resident edits

`resident.py` checks one local UTF-8 snapshot and successive rounds of byte
edits without changing the file. It accepts a single JSON array on stdin:

```json
["sha256:<lowercase raw base digest>", [[0, 0, "inserted text"]], [[3, 5, "replacement"]]]
```

To build this plan from successive versions, give `sender.py --session`
a UTF-8 JSON array of 1–63 strings. Each string is the complete next
snapshot. The base file provides the initial version separately.

```sh
python3 -IB scripts/check_edits/sender.py --base "$BASE" --session < versions.json > edits.json
python3 -IB scripts/check_edits/resident.py --compiler "$SPX" --base "$BASE" \
  --scratch "$TMPDIR" --summary < edits.json
```

The Python API `sender.session(base: bytes, candidates: list[bytes]) -> bytes`
returns the same compact plan with a trailing LF. It applies the single-attempt
selection rule to each adjacent pair. The digest prefix and LF add the same
cost to both candidate frames. A version must differ from its immediate
predecessor but can return to an earlier version. The sender replays the
whole plan with `resident.prepare` and compares every reconstructed snapshot.
Invalid input, a failed replay or a changed base on reread returns exit 2
with empty stdout. The sender never invokes the compiler or edits the base.

The versions JSON, plan, compiler input and cumulative source bytes each
have an 8 MiB limit. Every pair also passes the independent sender's source
and frame checks, including the preceding snapshot as a standalone base.
The versions JSON stays local. The compiler receives the initial source
frame and one digest-bound frame per round. Count these separately from
the local plan when comparing wire costs.

Each round contains 1–128 `[start, end, replacement]` edits, with offsets in
the immediately preceding source's UTF-8 bytes. Ranges are half-open, sorted,
disjoint and have strictly increasing starts; adjacent ranges are allowed.
Both endpoints must be UTF-8 boundaries. There must be 1–63 rounds. The client
checks all rounds before launching the compiler, derives each prior digest,
and refuses if the base changes before publication.

```sh
python3 -I -B scripts/check_edits/resident.py --compiler /absolute/path/semaprax \
  --base /absolute/path/input.spx --scratch /absolute/path/scratch < edits.json
```

The default uses `check --edits-json --multi` and returns brief replies,
including the base. `--full` requests full replies in the same process, each
matching the standalone `check --batch-json` reply for that reconstructed
source. Exit 0 means every check accepted, 1 means at least one source was
rejected and 2 means refusal. The client withholds output until all responses
are complete and the base reread matches. It never writes the base file.

For triage, append `--summary` to the resident command above. Choose at most
one of `--summary` and `--full`. Each source gets one line in order, even
when consecutive summaries match. A clean check returns `[]`. Otherwise
`[errors,warnings,code,span]` gives the counts and the first error, or
the first warning when there are no errors. The span is null or a half-open
UTF-8 byte range in that reconstructed source. Warnings alone leave exit 0.
Summaries carry no revision or edit authority. The Python functions `run`
and `run_supplied` accept `full=False, summary=True` for this mode.

The base and compiler must be absolute regular files. Use an absolute private
scratch directory for temporary output. The POSIX client limits the initial
source and each result to 256 KiB of source text. It caps raw input, compiler
requests and cumulative reconstructed source separately at 8 MiB each, and
compiler output at 16 MiB. The compiler timeout is 60 seconds. Use a trusted
compiler and stable filesystem. A change that is restored between reads can
escape detection. The client verifies source bytes, without locking the file
or granting write authority.

See the [edit contract](../../docs/DIAGNOSTIC-WRITER-V1.md#several-replacements-in-one-frame)
and [paired measurements](../../benchmarks/cross-language-v1/ailang/rename/README.md).
