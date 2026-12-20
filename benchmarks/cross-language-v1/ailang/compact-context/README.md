# Local checked source compaction costs

This measures the compiler's actual `editor-buffer compact-source-text`,
`compact-source`, `compact-source-reversible` and `compact-source-replay`
routes. The ten Kōdo source fixtures, all seven valid SEMAPRAX inputs from the
paired formatting comparison (including comments, strings and CRLF), and an
independent whitespace stress source supply a small local corpus. The formatting
fixture script is imported directly, hashed and required to contain seven valid
fixtures so the two experiments use exactly the same bytes. For each file it records exact source and response bytes,
SHA-256 and two pinned tokenizer counts. It reports each complete JSON wire,
including envelope and final newline; the raw text-only cost contains only the
actual stdout bytes. A separately counted reusable client instruction is a
stated framing cost, not a claim that agents understand or obey it. Input and
instruction costs can be added per request or amortized across a batch; the
receipt exposes the individual measurements and makes no guaranteed savings
claim.

The driver independently decodes strict JSON, verifies source/candidate
hashes, reconstructs the exact original from the reversible edits, checks both
original and compact source with the compiler and regenerates the candidate
through digest-bound replay. Mutation controls reject omitted, malformed,
reordered and non-whitespace edits, source drift and candidate changes. The
self-contained reversible wire and the raw view have different obligations:
the latter requires the client to retain the original. This does not measure
model behavior, network overhead, compiler runtime, output edits, or AILANG
source sizes. No source file is modified.

Run against an already-built compiler and an existing SSD scratch directory:

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/compact-context -p 'test_measure.py'
python3 -I -B benchmarks/cross-language-v1/ailang/compact-context/measure.py --compiler "$SPX" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/compact-context-local.json"
```

The receipt binds compiler, script and tokenizer identities. Review it before
saving a revision-specific `local.json`; observations remain local to the
measured binary. The run isolates HOME and TMPDIR under scratch.
