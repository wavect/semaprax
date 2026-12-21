# Reproduce the lint comparison

See the [study](../../../docs/INTENT-LINT-REVIEW.md) and [responses](linting.json).
Use the [pinned checkout and build instructions](README.md#inputs) for
Intent, SEMAPRAX, Python and the two cached tokenizers. This experiment
uses no target runtime, Thera checkout or solver. Run on a stable filesystem
with trusted local compilers, preinstalled dependencies and private scratch
storage. The programs are checked without executing their bodies.

Set `SPX` and `INTENTC` to the absolute executable paths and `INTENT` to
the clean pinned Intent checkout. Use a fresh private `BUILD` directory
outside any Cargo workspace for the stage-two build. Intent expects Cargo's
default target path inside its temporary project. Run one command at a time
from the repository root.

```sh
t=benchmarks/cross-language-v1/intent
(cd "$BUILD" && unset CARGO_TARGET_DIR && TMPDIR="$BUILD" CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 "$INTENTC" build --target rust "$INTENT/selfhost/linter/lint_main.intent")
set -- --stage2 "$BUILD/lint_main" --compiler "$SPX" --intentc "$INTENTC" --upstream "$INTENT" --scratch "$SCRATCH"
"$PY" -I -B "$t/linting.py" "$@" > "$SCRATCH/first.json"
"$PY" -I -B "$t/linting.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/second.json"
cmp "$SCRATCH/first.json" "$SCRATCH/second.json"
"$PY" -I -B -m unittest discover -s "$t" -p test_linting.py -v
SPX="$SPX" SEMAPRAX_AUDIT_SCRATCH="$SCRATCH" "$PY" -I -B -m unittest discover -s scripts/verification_audit -p test_lint_delta.py -v
```

The [driver](linting.py) pairs [Intent](lint.intent) with
[SEMAPRAX](lint.spx), checks formatting and graph revision, and generates
the invalid program, rename and revision controls in private storage.
It pins four older studies, source inputs, tools and drivers. The Git
check and executable digests are independent. Build the Intent binary
yourself from that checkout. A rebuild can have a different digest and
change receipt costs. Use `--verify` with the committed archive only when
the pins match. The offline test rechecks the committed bytes and costs
without invoking a compiler.

Every measured command records its exit code and both unmodified streams.
Each archived response has only one nonempty stream. The cost includes
trailing newlines and excludes instructions, paths passed as arguments,
source input, process startup and any surrounding conversation. Add the
costs of successive responses when following up on a summary or brief.
The brief delta replays the full receipt privately before returning a
digest. This measures response size, without claiming a reduction in
execution work.
