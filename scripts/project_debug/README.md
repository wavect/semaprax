# Debug a Project from its actual interpreter visits

Use this tool to see which branch ran, how often a function's expressions
were visited and where two runs first diverged. The [AiLang agent debugging
workflow](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Agent-Debug-Workflow.md)
encourages investigation without application edits. Here the
[prepared Project interpreter](../../docs/PROJECT-PREPARED-INTERPRETER-V1.md)
already emits source events. The tool uses that same evaluator and adds a
structural comparison, replay and bounded views. It runs locally on the
reference interpreter. It cannot attach to a process, step machine code or
measure time.

## Run and replay

From the repository root, set `LIB` to an absolute, trusted
`libsemaprax-*.rlib` from the matching focused development build in
`$CARGO_TARGET_DIR/debug/deps`. Use a private target directory under this
worktree's `target`. Set `PY` to Python 3.13 and `SCRATCH` to an existing
private directory, both absolute. This local run used macOS arm64.
Run the commands separately.

```sh
export TMPDIR="$SCRATCH"
tool=scripts/project_debug
export SPX_PROJECT_CAPTURE="$SCRATCH/capture"
rustc --edition=2021 --extern semaprax="$LIB" \
  -L dependency="$CARGO_TARGET_DIR/debug/deps" "$tool/capture.rs" -o "$SPX_PROJECT_CAPTURE"
set -- --helper "$SPX_PROJECT_CAPTURE" --scratch "$SCRATCH" \
  --manifest "$PWD/examples/calculator-project/semaprax.toml" --role test
"$PY" -I -B "$tool/session.py" "$@" > "$SCRATCH/summary.json"
"$PY" -I -B "$tool/session.py" "$@" --verify "$SCRATCH/summary.json"
"$PY" -I -B "$tool/session.py" "$@" --focus 2 --radius 1
"$PY" -I -B "$tool/session.py" "$@" --full > "$SCRATCH/full.json"
"$PY" -I -B "$tool/test_session.py" -v
```

[The captured summary](calculator.json) used 655 bytes for 60 visits in
61 fuel steps. The test entry made six observed call-expression visits.
The window above took 976 bytes. The full report with the embedded trace
took 30,530 bytes. Sizes count UTF-8 bytes through the final LF. The
summary excludes the return value, source text and host paths. It still
exposes stable IDs and failure status. A focused view also identifies
logical project paths. Use `--full` only when exposing return values and
the complete trace is appropriate.

## Compare two revisions

Append `--baseline /absolute/old/semaprax.toml` to inspect two live
Projects. Use the same Project schema, name, role, module and stable root ID.
The report names the baseline and current outcomes separately. It compares
the ordered visits by depth, function ID, phase, structural role within the
function, operation and call target. Each role comes from that revision's
own resolved expression tree. A path like `body.tail.else` means the
alternate arm of the tail conditional. Expression IDs join events to
that tree **only within the current revision**.

`comparison.first` holds a zero-based index and the two events, with
`null` for the side that ended early. It is itself `null` if no structural
visit differs. `outcomeChanged` compares the actual results including
integer values or complete normalized statuses. `fuelChanged` compares
fuel use. A mere line shift, new literal or changed variable read can
leave the observed structure unchanged. These observations cannot prove
behavioral equivalence.

The live [branch regression](test_session.py) uses two copies of the
calculator Project. One arm adds 19 and 23 and the other subtracts 8
from 50. Changing the condition preserves the answer 42 and changes event
3 from `body.tail.then` to `body.tail.else`. The comparison used 1,098
bytes. Changing only an addend instead changes the result while preserving
the entire sequence of structural visits.

## Read the report

- Each `functions` row contains six counts in order. These are expression
  visits, maximum zero-based depth, call-expression visits, requires visits,
  body visits and ensures visits. The final three add up to the first.
  A visited call expression may fail while evaluating its arguments.
- Each event row contains index, fuel step, depth, stable function ID,
  phase, structural path, operation, call target or empty string, logical
  file, line, column, byte start and byte end. Repeated visits stay in
  order. `--focus I` selects current event I. `--radius R` adds up to R
  neighbors on each side, from zero through eight, clipping at either end.
- `status` distinguishes a return, a language failure with domain and code,
  fuel exhaustion and depth exhaustion. The trace has one terminal outcome.
  For a failed run `last` shows the last observed visit if there was one.
  That visit need not identify the failing instruction. The tool never
  fabricates returns or statuses for intermediate frames.
- `--full` includes the exact compiler envelope as a JSON string under
  `trace`. Decode the report first to recover the canonical trace wire.
- Exit 0 means the requested observation succeeded, including a language
  failure or a difference. Exit 2 indicates refusal with no report.
  Examples include `trace-truncated`, `incompatible-roots`, `event-range`,
  `budget-exceeded`, `execution-refused` and `replay-mismatch`.

## Limits and trust

The default role is `entry`. Select `test` for the Project test root.
`--steps` accepts 1 through 1,000,000 and defaults to 100,000. `--events`
accepts 1 through 4,096 and defaults to 4,096. A 1 MiB trace ceiling
also applies. Any dropped event refuses the entire observation.
`--max-bytes` limits the final report to 1 through 4,194,304 bytes. Defaults
are 8,192 for compact views and 4,194,304 for full reports.

The helper admits the interpreter's prepared profiles and further restricts
the selected closure to indexed scalar literals, places, unary and binary
operations, blocks, conditionals and direct non-generic calls. Unsupported
expression forms, a structural path over 512 bytes, an oversized index
or an unverified origin refuse the observation. The helper uses held-input
authentication and rechecks the project before releasing bytes. For each
capture it verifies the complete trace against the selected revision,
runs again without tracing to compare outcome and fuel, then repeats the
traced execution for exact equality. Each helper process has a 45-second
deadline. Comparisons recapture both Projects to detect drift.

`manifest` binds the exact manifest bytes. `capture` hashes the helper's
ordered transcript of source digests, expression positions and trace,
including source digests for files outside the observed path. The report
also binds the helper binary. `--verify` recomputes from the caller's
explicit paths and demands byte equality in the selected mode. A different
helper build may invalidate earlier output. Receipts cannot choose tools
or source paths and provide no publisher authentication. Use trusted
local tools and stable private inputs. Separate rechecks do not provide
an atomic view across two changing directories.
