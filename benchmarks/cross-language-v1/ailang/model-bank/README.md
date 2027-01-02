# SPX model answers on the structured input task

The [four-task extension](suite/README.md) also measures the effect of
adding only the final newline to the exact response.

On December 21, 2026 two models produced the right validation logic but
neither answer ran as submitted. Both failed `SPX-G170` in the public and
hidden projects. The [Project loader](../../../../docs/PROJECT-MANIFEST-V1.md)
requires canonical source. After the SEMAPRAX formatter changed whitespace
alone on private copies, both candidates passed both sets of checks.

| Reported model | Input tokens | Output tokens | Raw public / hidden | After formatting |
| --- | ---: | ---: | --- | --- |
| `claude-haiku-5-5` | 956 | 531 | SPX-G170 / SPX-G170 | Both passed |
| `claude-sonnet-5-5` | 935 | 131 | SPX-G170 / SPX-G170 | Both passed |

**Raw score 0/2. Formatting-only recovery 2/2.** The second measurement
keeps the original failures in the [score report](results.json).
The wrong-precedence control passed the public vectors and returned a
wrong answer on the hidden vectors. Removing its final newline produced
`SPX-G170`. Formatting that control still left the hidden failure.

The [guidance calibration tool](calibration/README.md) compares matched
first attempts on separate calibration and held-out tasks. This historical
bank lacks the required matched prompt levels and cannot measure savings.

## Collection

The [prompt](prompt.txt) supplies the callable interface, expression forms
and public error precedence from the [validation task](../../tasks/structured-input-error-handling-v1/EQUIVALENCE.md).
It contains no candidate body, project test vectors or hidden files.
The operator supplied the same bytes via stdin to two single-turn Claude
Code subscription sessions with tools disabled. The [collection record](collection.json)
retains the system prompt and requested aliases in run order. The
[bank](bank.json) contains the reported model IDs, exact response strings
and token counts. Input counts include reported cache creation and reads.
Output counts include thinking. No provider envelope, credentials,
billing estimate or unreported sampling setting is included.

This small sample asks whether the language can accept answers to a
specified task. Two answers to one public task give no model ranking,
cross-language advantage or estimate of generalization. The task is in
the validation split. The hidden overlay was withheld from the prompt,
but it is public in Git and training exposure is unknown. Model IDs and
usage are operator-supplied records. Digests bind those records without
authenticating a provider response or freezing model weights.

## Replay the local score

Use Python 3.11 or later on POSIX. Set `SPX` to an absolute path to the
trusted compiler, and `SCRATCH` to an existing absolute private directory.
Run each command separately from the repository root.

```sh
p="$PWD/benchmarks/cross-language-v1/ailang/model-bank"
python3 -I -B "$p/test_score.py"
python3 -I -B "$p/score.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --bank "$p/bank.json" --verify "$p/results.json"
```

Replay makes no provider request. It binds the bank, prompt, collection
notes, scorer, harness, adapter and task inventories, both fixture trees,
compiler digest, OS release, machine and Python version. A different tool
or host may change the report. Omit `--verify` to collect a fresh local
report and keep the committed one for comparison. A completed evaluation
exits 0 even when a model failed. A stale report, malformed bank, failed
control or invalid invocation exits 2 without a score on stdout.

## What gets executed

The [scorer](score.py) accepts two through sixteen distinct reported model
names for the fixed prompt. Bank rows permit only the fields in the
example. Record an unavailable attempt with `status` set to `unavailable`
and null answer and counts. Keep every attempted model in the denominator.
Answers that fail the fixed module header, expression vocabulary or
8 KiB bound remain `refused`. The compiler checks the syntax and semantics
of admitted answers. The scorer never runs generated shell commands.

Each admitted answer replaces only `src/candidate.spx`. The two independent
temporary projects differ only in `src/app.spx`. The [existing adapter](../../run.py)
runs `semaprax run .` for each, even if the public phase failed. It expects
exit zero and stdout `0`. Each stage has its own process group, a minimal
environment, a 30-second execution deadline and a 64 KiB output bound.
Use trusted worktrees and tools. These precautions provide no OS sandbox.

Only matching `SPX-G170` candidate diagnostics on both phases allow
recovery. A separate copy receives `semaprax fmt src/candidate.spx` and a
second pass with `--check`. The scorer rejects scaffold drift and refuses
a changed token sequence. Recovered source hashes and both new outcomes
are separate from the exact submitted hashes and scores. No repair model
gets another turn. Unavailable, refused and ineligible rows stay visible.

The [official adapter decision](../../../../docs/CROSS-LANGUAGE-RUNNABLE-ADAPTER-V3.md),
the two-host pilot and the held-out specialization protocol remain
unchanged. This is a local validation run using the legacy project adapter.
