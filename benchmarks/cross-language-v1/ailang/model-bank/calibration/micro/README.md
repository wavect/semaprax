# How much guidance helps with a three-way code edit?

On this small Qwen2.5 0.5B Instruct run, start with the task and the
three options, then check the result. **Two of four held-out answers
still failed.** The full micro-edit reference helped with a contract
and hurt on ownership and the delivery fee. Neither prompt repaired
the mixed-integer diagnostic. There is too little evidence to recommend
a default for free-form programming.

## Results

[Calibration](records/selection.json) used four tasks, one fresh process
per cell, with the same tasks at all four levels. The [frozen plan](records/plan.json)
required at least 50% raw success, a 95% Wilson lower bound of at least
15% and no refusals. These are exploratory thresholds. Two of four
barely clears them. The shortest qualifying level was task-only.

| Guidance | Compiled | Passed both inputs | Input + output tokens | Median ms |
|---|---:|---:|---:|---:|
| Task only | 3 | 2 | 645 | 810 |
| One hint | 4 | 2 | 745 | 849.5 |
| Compact | 3 | 2 | 1,333 | 1,218 |
| Full | 4 | 2 | 2,829 | 2,457 |

The [held-out report](records/report.json) compares that selection with
the full reference once. Each cell below gives the result, total tokens
and end-to-end milliseconds. The [answers](records/held_out.json) retain
separate raw and formatted checks for compilation, public behavior and
withheld behavior.

| Held-out edit | Task only | Full reference |
|---|---|---|
| Rate limiter postcondition | Public failure, 209, 894 | Pass, 755, 2,490 |
| Borrow before storing | Pass, 244, 970 | Type error, 786, 2,722 |
| Delivery fee | Pass, 259, 1,118 | Public failure, 804, 2,990 |
| Repair SPX-T208 | Type error, 234, 990 | Type error, 784, 2,808 |

Task-only used 946 tokens versus 3,129, a 69.77% reduction across all
four matched first attempts including failures. The 95% Wilson intervals
for success are wide and overlap (15.0–85.0% versus 4.6–69.9%).
The report's `confirmed` means the predeclared thresholds held. It
does not establish superiority. Random choice would average one in three.
There were no unavailable responses, refusals or formatting recoveries.
The grammar forces a choice, limiting refusal evidence. No repair
was attempted, so savings including repair are unavailable.

## Controls and limitations

- [Task selection](records/task-selection.json) is separate from prompt
  selection. Calibration and held-out families are disjoint. Both
  cross-split and guidance overlap measured 0% on eight-word shingles.
  Before collecting answers we ran each option through the compiler and
  corrected ambiguous options involving implicit text borrowing and
  contextual integer typing. Only one option passed both inputs per task.
  Withheld literals were absent from the model prompts. The published
  tasks are no longer private. Training exposure is unknown.
- The [runner](study.py) sends the scheduled prompt in a single ChatML
  turn with a pinned system message. The full level is the complete
  2,775-byte reference for this bounded task. Each cell starts a fresh
  offline CPU process with an empty home, two threads, greedy decoding,
  seed 671 and a grammar containing its three literal options. The model
  has no tools, skills, history or filesystem interface. The local
  GGUF digest identifies the weights. No model file is redistributed.
- Each [calibration](records/calibration/) and [held-out](records/held_out/)
  trace retains the request digest, grammar, exact stdout and performance
  counters. The runner removes only the client's end marker. The input
  count covers the rendered prompt. Output counts decoded evaluations
  excluding the stop token. Latency includes launch and model loading,
  excludes scoring and preserves a 16,651 ms first-launch outlier.
- [Scoring](score.py) accepts only a listed fragment, runs the pure program
  on both inputs and also scores formatted source. Identical compiler
  observations are reused within the process. The model never sees
  diagnostics from the attempt. The [evaluator](../calibrate.py) checks
  the bank and rejects inconsistent model, tool and usage evidence.
  These local records do not authenticate the collector.

## Offline replay

Use Python 3.11 or newer, the SEMAPRAX compiler and a private scratch
directory. From the repository root run

```sh
D=benchmarks/cross-language-v1/ailang/model-bank/calibration/micro
python3 -IB "$D/study.py" replay --compiler "$SPX" --scratch "$SCRATCH" --records "$D/records"
```

This rechecks all 24 answers and compares the banks, selection and report
byte for byte without inference. The recorded compiler matched on the
original replay. A rebuild may have different bytes, which replay reports.

For a separate collection use a new directory and the exact local model
and client in the plan. The runner creates the records directory at freeze
and refuses to overwrite a phase. Never pool a new collection with this one.

```sh
for phase in freeze run; do
  python3 -IB "$D/study.py" "$phase" --compiler "$SPX" --scratch "$SCRATCH" \
    --records "$NEW" --model "$GGUF" --client "$LLAMA_COMPLETION" || exit 1
done
```
