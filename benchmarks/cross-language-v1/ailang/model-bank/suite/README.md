# Four more SPX validation tasks

The first [bank](../README.md) measured two responses to a structured input
task. This extension adds four new tasks and eight separate generations.
Each prompt asked for one final newline. Every answer as returned by the
CLI ended at the closing brace. We cannot tell where the newline was lost.

The [paired experiment](paired/README.md) reuses these eight answers,
adds AILANG files and SPX expressions, and charges a retry separately.

| Task and public prompt | Haiku tokens in / out | Sonnet tokens in / out | Raw passes | After one LF | After compiler formatting |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Nonnegative residue](residue.txt) | 975 / 876 | 954 / 273 | 0/2 | 1/2 | 2/2 |
| [Closed interval](interval.txt) | 971 / 680 | 950 / 96 | 0/2 | 2/2 | 2/2 |
| [Floor quotient](quotient.txt) | 968 / 1,010 | 947 / 267 | 0/2 | 0/2 | 2/2 |
| [Helper composition](compose.txt) | 1,008 / 383 | 987 / 222 | 0/2 | 1/2 | 2/2 |
| **Total** | **3,922 / 2,949** | **3,838 / 858** | **0/8** | **4/8** | **8/8** |

Both the public and hidden project must pass to earn one success.
Adding LF recovered one Haiku answer and three Sonnet answers.
The formatter changed the non-whitespace token sequence in three answers.
The field `token_change` separates those rows from whitespace-only changes.
All eight raw failures remain in the [report](results.json) as `SPX-G170`.
The original bank has its own denominator.

## Collection and scoring

The [collection record](collection.json) covers the four tasks in order,
each with one Haiku and one Sonnet call using the same public prompt, no
tools and one turn. The banks retain the exact answer strings and model
identifiers reported by Claude Code. Input tokens include cache reads and
creation. Output tokens include thinking. The token figures measure this
transport and prompt, including overhead. The model names and usage are
operator records. A digest cannot authenticate model weights or responses.

[The scorer](evaluate.py) uses the [existing adapter](../score.py) with
new private projects. It checks the fixed module and function prefix,
restricts expression tokens, and runs public and hidden projects separately.
Python integer oracles generate expectations for three public and five
hidden vectors per task. The prompt contains neither set. The vectors
are visible here in Git. These are validation examples outside the official
held-out task inventory.

Each transformation starts from the original answer. One adds a missing
LF and nothing else. The other runs `semaprax fmt` and checks the resulting
source with `fmt --check`. The scorer reuses results only for identical
candidate bytes within a task. A missing or inadmissible answer stays
in the denominator. Model output never becomes a shell command.

Every task includes a reference and an incorrect control. Removing their
final LF must produce the canonical-source failure. Restoring LF or
formatting must recover the reference and leave the incorrect control
passing public cases but failing hidden cases. The controls catch negative
residues, inverted ranges, truncation instead of floor division and omitted
clipping. The report includes all control outcomes.

## Replay

Set `SPX` to an absolute trusted compiler path and `SCRATCH` to an
absolute private directory. Use Python 3.11 or later on POSIX. From the
repository root run these commands individually.

```sh
d=benchmarks/cross-language-v1/ailang/model-bank/suite
python3 -I -B "$d/test_evaluate.py"
python3 -I -B "$d/evaluate.py" --compiler "$SPX" --scratch "$SCRATCH" --verify "$d/results.json"
```

Replay is offline. The receipt binds the executable, host, Python,
scoring tools, prompts and bank files. A separate build typically has
a different digest. Omit `--verify` to obtain a new report. A stale
receipt or failed control exits 2 and publishes no score. Eight samples
on one host cannot establish a model or language ranking.

## Choose the next task to sample

[confidence.py](confidence.py) reads saved outcomes offline. Run these commands
from this directory. The first command accepts the exact published
[results](results.json) and pairs the raw and formatter columns. The second
recomputes the report and checks every byte.

```sh
python3 -ISB confidence.py --archived-suite < results.json > report.json
python3 -ISB confidence.py --archived-suite --verify report.json < results.json
```

All eight original failures and eight formatter passes remain visible. Each
task and model has only one answer. A raw score of 0/1 gives a 95% Wilson
interval of 0 to 0.793451, so this sample cannot support a model ranking.

For new attempts use `python3 -ISB confidence.py < attempts.json`. This example
writes a reproducible input with two measurements and a missing task.

```sh
python3 -SB - <<'PY' > attempts.json
import json
from confidence import INPUT_SCHEMA, inventory_digest
tasks, models = ["parse", "sum"], ["local"]
samples = [
    dict(id="one", task="parse", model="local", status="answered", raw="failed", repaired="passed"),
    dict(id="two", task="parse", model="local", status="answered", raw="passed", repaired=None),
]
print(json.dumps(dict(schema=INPUT_SCHEMA, tasks=tasks, models=models,
                      inventory=inventory_digest(tasks, models), samples=samples)))
PY
```

Each attempt needs a unique ID. Use `refused` or `unavailable` with both
outcomes null when no answer was scored. Those attempts count toward
`attempted` and `not_run`. An unmeasured repair is also null. Only measured
passes and failures enter the interval for that stage. An empty denominator
produces a null interval. The report lists every task and model pair.

The next-task order favors tasks missing raw measurements for more models,
then the largest total width of measured raw intervals, then fewer attempts,
then task name. Repairs never change the order. The digest covers sorted
inventory names and a separate digest binds all supplied outcomes and IDs.
Changing input order has no effect. `--max-bytes N` refuses oversized reports
before output. Input is bounded at 8 MiB and output at 16 MiB.

Intervals assume independent Bernoulli trials under the same conditions.
Correlated retries, model drift, selective reporting and repeated inspection
limit interpretation. Use the order to choose further measurements. The
script cannot authenticate a provider or establish that a task was unseen.
