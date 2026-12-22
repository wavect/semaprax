# Reproduce the seventh Thera study

Use the trusted local Thera checkout, frontend, interpreter and Python
environment in the [original comparison](README.md). Use the private
target directory, offline dependencies and single-job build settings in
the [fourth study](FEEDBACK.md). Set the absolute paths there before
running the commands below. Each driver invokes local programs with the
operator's permissions. Run one command at a time.

## Live replay

```sh
env MallocNanoZone=0 MallocSpaceEfficient=1 cargo test --config profile.test.package.semaprax.codegen-units=128 -j 1 --offline --locked -p semaprax --test projections -- editor_buffer:: --nocapture --test-threads=1
export SPX="$CARGO_TARGET_DIR/debug/semaprax"
t=benchmarks/cross-language-v1/thera
set -- --compiler "$SPX" --scratch "$SCRATCH" --thera "$TH" --frontend "$fe"
"$PY" -I -B "$t/incremental.py" "$@" > "$SCRATCH/incremental.json"
"$PY" -I -B "$t/incremental.py" "$@" --verify "$SCRATCH/incremental.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/incremental.json" "$SCRATCH/repeat.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/seventh.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/seventh.json" > "$SCRATCH/paired.json"
cmp "$SCRATCH/seventh.json" "$SCRATCH/paired.json"
```

The [driver](incremental.py) starts two fresh Thera LSP processes.
Each receives a fixed sequence of Content-Length framed JSON-RPC
messages on stdin. The request and response URI prefix is replaced by
`file:///fixture` for the archive. One run has the provider and consumer
files on disk. The other supplies only open buffers. Both runs use
`rootUri: null`. A separate method probe compares the active parameter
and first checked SEMAPRAX insertion. A surplus argument must yield no edit.
Each server is also asked to rename one of two same-spelled methods
on unrelated owners. The driver applies returned edits in scratch
and checks the resulting Thera file, including the collision probe when
the server returns an edit. SEMAPRAX previews are checked in memory.

The project comparison copies the calculator manifest and its three
sources into private scratch. The driver requires warm and cold results
to agree, checks the original project after rejected and accepted overlays,
and verifies each file's bytes. The two example projects exercise a broken
provider reference and recovery. Their source syntax and file counts differ.

For independent sketches, the driver switches each of the six programs
to its edited variant one at a time and then restores all six together.
The default and incremental sessions run twice, once with only mutation
requests and once with counters and readbacks after every generation.
The driver also executes eight independent cold validations. Timings
and absolute paths are excluded from the receipt.

## Offline checks

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_incremental.py -v
"$PY" -I -B -m unittest discover -s "$t" -p test_sessions.py -v
```

[Offline tests](test_incremental.py) inspect the [editor observations](incremental.json)
and [execution archive](seventh.json), compare driver and tool hashes,
reconstruct expected buffers and recount each message. Use your own
first receipt for a fresh build. The checked-in files retain the digests
of the tools that produced them. Read the [study](../../../docs/THERA-INCREMENTAL-REVIEW.md)
for interpretation and limits.
