# How much language guidance does a model need?

[calibrate.py](calibrate.py) picks the shortest sufficient first-attempt
guidance for each model, then checks that choice on held-out tasks. It works
offline from recorded attempts.

The [local Qwen micro-edit study](micro/README.md) records 24 first attempts
and an offline replay. Its recommendation applies only to choosing a
fragment from three options. The [evaluator tests](test_calibrate.py) use
synthetic records.

The existing [bank](../README.md), [suite](../suite/README.md) and
[paired runs](../suite/paired/README.md) do not qualify as input. They have no
matched guidance levels and no latency. Their tasks cover neither ownership nor
application edits, and their test vectors are public in Git.

## The ladder

| Level | Text after the task prompt |
| --- | --- |
| `task_only` | none |
| `hint` | one line, at most 400 bytes |
| `compact` | a short reference |
| `full` | the full reference |

Each level must be longer than the one before it. You supply the text. The
[agent quick reference](../../../../../docs/AGENT-QUICK-REFERENCE.md) is a natural
`full` level, and an excerpt of it could be `compact`.

## Run a study

1. Write a draft plan and the files it names in one private directory.
2. `freeze` it. This pins every file by SHA-256 and runs the contamination checks.
3. `schedule` the calibration phase and collect each listed attempt yourself.
4. `select` a level for each model.
5. `schedule` the held-out phase, collect it, then `evaluate` once.

From the repository root, with Python 3.11 or newer and `S` set to the study
directory:

```sh
T=benchmarks/cross-language-v1/ailang/model-bank/calibration
python3 -I -B "$T/calibrate.py" freeze "$S/draft.json" --out "$S/plan.json"
python3 -I -B "$T/calibrate.py" schedule "$S/plan.json" --phase calibration --out "$S/calibration-schedule.json"
python3 -I -B "$T/calibrate.py" select "$S/plan.json" --calibration "$S/calibration.json" --out "$S/selection.json"
python3 -I -B "$T/calibrate.py" schedule "$S/plan.json" --phase held_out --calibration "$S/calibration.json" --selection "$S/selection.json" --out "$S/held-out-schedule.json"
python3 -I -B "$T/calibrate.py" evaluate "$S/plan.json" --calibration "$S/calibration.json" --selection "$S/selection.json" --held-out "$S/held-out.json" --out "$S/report.json"
```

To replay a step, use `--verify FILE` in place of `--out FILE`. It recomputes
the result and compares every byte. `--out` never replaces an existing file.
Refused input exits 2.

## Draft plan

This example is shortened. A real draft needs every ladder level, at least one
calibration task and held-out tasks in all four categories: `contracts`,
`ownership`, `application_edits` and `diagnostics`.

```json
{
  "schema": "semaprax.guidance-draft.v1",
  "environment": {
    "client": "client name and version",
    "settings": {"max_turns": 1},
    "system_prompt": {"file": "system.txt"},
    "toolchain": [{"name": "semaprax", "version": "...", "sha256": "..."}],
    "tools": [],
    "skills": []
  },
  "models": [{"id": "small-model", "revision": "exact-reported-id-1", "size": "small"}],
  "ladder": [
    {"level": "task_only", "guidance": null},
    {"level": "hint", "guidance": {"file": "hint.txt"}}
  ],
  "task_selection": {"file": "task-selection.json"},
  "tasks": [{
    "id": "task-1",
    "split": "held_out",
    "family": "ledger",
    "category": "ownership",
    "prompt": {"file": "task-1.txt"},
    "withheld_markers": ["text that appears only in the withheld checks"]
  }],
  "repetitions": {"calibration": 3, "held_out": 3},
  "thresholds": {
    "stage": "raw",
    "min_success_bps": 8000,
    "min_lower_bps": 5000,
    "max_refusal_bps": 500
  },
  "order_seed": "any fixed text"
}
```

`toolchain` pins the compiler and evaluators. `tools` and `skills` list what
the model could use, each as `{"name", "sha256"}`. At least one model must be
`small`.

Task selection (#3840) has its own receipt, which has no field for a guidance
level:

```json
{"schema": "semaprax.guidance-task-selection.v1", "basis": "how tasks were chosen", "tasks": ["every-task-id", "sorted"]}
```

## Record attempts

Send `prompts[prompt_sha256]` from the schedule in a new session for each cell.
Copy `phase`, `plan`, `selection` and `environment` from the schedule into the
bank, set `schema` to `semaprax.guidance-bank.v1`, and add `attempts`:

```json
{
  "cell": "held_out/small-model/task-1/hint/1",
  "kind": "first",
  "session": "unique session ID",
  "reported_model": "exact-reported-id-1",
  "prompt_sha256": "from the schedule",
  "repair_prompt": null,
  "parent_sha256": null,
  "tools": [],
  "skills": [],
  "tool_calls": [],
  "status": "answered",
  "answer": "exact returned text",
  "input_tokens": 900,
  "output_tokens": 300,
  "latency_ms": 4100,
  "verdict": {
    "raw": {"compile": "failed", "public": "not_run", "withheld": "not_run"},
    "formatted": {"compile": "passed", "public": "passed", "withheld": "passed"}
  },
  "failure": "formatting"
}
```

The numbers above only illustrate the format. Count cache reads and writes as
input and thinking as output. Use `null` for anything the provider did not report.

- `status` is `answered`, `refused` or `unavailable`. The last two have a null
  answer, `not_run` checks, and failure `refusal` or `provider_error`.
- `raw` scores the returned bytes. `formatted` scores them after the compiler's
  formatter, with no further model call.
- `failure` is null for a raw pass and `formatting` if only the formatted
  answer passed. Other compile failures are `malformed_answer`, `noncanonical`,
  `syntax`, `type`, `contract`, `ownership`, `capability` or `other_compile`.
  Answers that compile but fail use `public_behavior` or `withheld_behavior`.
- A failed answer may have one `repair` attempt. It uses the same cell, a new
  session, the exact `repair_prompt` and its digest, and the SHA-256 of the
  failed answer as `parent_sha256`.

## How the choice is made

A level is sufficient when, at the declared `stage`, its success rate, the
lower end of its 95% Wilson interval and its refusal rate all meet the
thresholds. Limits are in basis points, so 8000 means 80%. Every scheduled
attempt stays in the denominator, including refusals and provider errors. The
shortest sufficient level wins. `longer_but_insufficient` lists longer levels
that missed the thresholds.

Small samples rarely clear a strict interval. Four passes out of four give a
lower bound of about 51%.

The held-out phase runs the selected level and `full` on the same tasks. The
report says `confirmed`, `not_confirmed` or `no_sufficient_level`, and a poor
held-out result never changes the selection. Raw checks, formatting recovery
and repair are counted separately. Tokens, latency, refusals, intervals and
failure categories appear per level and per task, and every attempt is listed.

Savings compare tokens within one model. They are refused when any usage is
missing. The figure including repairs is also refused unless every failed
answer in both arms was retried. Read savings beside the success counts.

## What gets refused

- A reported model that differs from the plan, or a planned revision that
  contains `latest` or has no digit.
- Tool, skill or tool-call records outside the declared inventory.
- Missing, duplicate or unscheduled attempts, and reused sessions.
- Any pinned file that changed after `freeze`.
- A task family in both splits, or a held-out prompt sharing over 50% of its
  eight-word sequences with a calibration prompt, measured on the shorter one.
- Guidance containing over 20% of a held-out prompt's eight-word sequences.
- A withheld marker in any prompt, guidance text or repair prompt.

## Limits

- The tool does not run the compiler or the tests. Verdicts, usage, model
  identities and tool inventories are your records. A digest proves the records
  did not change, not that they were true.
- It cannot detect held-out results seen early, an unreported collection or a
  deleted report. Keep the study private until the evaluation is finished.
- The overlap checks miss paraphrases and translated tasks.
- Training exposure is always reported as `unknown`.
- Repetitions of one task are correlated, so the intervals can be too narrow.
  Check the per-task rows before trusting a total.
- The recommendation is advisory and applies to the recorded models, prompts,
  tools and tasks. It does not rank models or languages.

## Test

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/model-bank/calibration/test_calibrate.py
```
