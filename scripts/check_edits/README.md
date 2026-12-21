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

## Resident edits

`resident.py` checks one local UTF-8 snapshot and successive rounds of byte
edits without changing the file. It accepts a single JSON array on stdin:

```json
["sha256:<lowercase raw base digest>", [[0, 0, "inserted text"]], [[3, 5, "replacement"]]]
```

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
