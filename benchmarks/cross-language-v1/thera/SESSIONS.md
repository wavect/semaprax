# Reproduce the sixth Thera study

Use the trusted local Thera checkout, frontend, interpreter and Python
environment in the [original comparison](README.md). Use the private
target directory, offline dependencies and single-job build settings in
the [fourth study](FEEDBACK.md). Set the absolute paths there before
running the commands below. Each driver invokes local programs with the
operator's permissions. Run one command at a time.

## Live replay

```sh
env MallocNanoZone=0 MallocSpaceEfficient=1 cargo test --config profile.test.package.semaprax.codegen-units=128 -j 1 --offline --locked -p semaprax --test projections -- editor_buffer:: doc_projection:: --nocapture --test-threads=1
export SPX="$CARGO_TARGET_DIR/debug/semaprax"
t=benchmarks/cross-language-v1/thera
set -- --compiler "$SPX" --scratch "$SCRATCH" --thera "$TH" --frontend "$fe"
"$PY" -I -B "$t/sessions.py" "$@" > "$SCRATCH/sessions.json"
"$PY" -I -B "$t/sessions.py" "$@" --verify "$SCRATCH/sessions.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/sessions.json" "$SCRATCH/repeat.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/sixth.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/sixth.json" > "$SCRATCH/paired.json"
cmp "$SCRATCH/sixth.json" "$SCRATCH/paired.json"
```

The [session driver](sessions.py) repeats the previous two spelling
experiments first and requires the original diagnostic transcript and
costs. It waits for the opening proposal, validates every edit against
the known good source, sends acceptance and waits for acknowledgment.
It then retries the stale acceptance, corrupts the final member and
requires exact readback. The archive separates this audit from the
normal two-turn exchange and also records the combined cost.

The directory control reruns both Thera checks in one temporary directory
using the same six filenames. It counts the first six files once, charges
both commands and both replies, and assigns zero tokens to the second
set of writes. A second lower bound excludes the raw programs for both tools.
We count the session approval in a separate row. The one-shot check
control charges both commands and replies with all edit traffic free.
These are traffic models over actual tool output. The driver also writes
an unused binding in each language inside temporary scratch, checks
strict-mode exit codes, requests repairs and repeats the strict check.
Four additional files per language check references before and after a
rename, on target removal and on reuse of the old name. The driver
requires the resolved SEMAPRAX target identity and name, and checks
the actual Thera diagnostic count. Each fixture includes an inert
reference in an inline code span.

For a new local compiler, compare with the receipt from its own first
run. The checked-in files pin the original compiler and tools. Even a
functionally equivalent rebuild can have a different digest.

## Offline checks

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_sessions.py -v
"$PY" -I -B -m unittest discover -s "$t" -p test_repairs.py -v
```

The [tests](test_sessions.py) reconstruct the messages from the fixtures,
verify the [archived session](sessions.json) and [execution results](sixth.json),
check driver identities and reject altered proposals. See the
[study](../../../docs/THERA-SESSION-REVIEW.md) for limitations.
