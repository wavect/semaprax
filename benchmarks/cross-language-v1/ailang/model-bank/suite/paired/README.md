# Paired validation runs

The [JSON transport follow-up](transport/README.md) records a new
complete-file trial and two expression rounds. It includes a command for
validating all four tasks together. The original measurements below stand.

Two models answered the same four [public specifications](../README.md).
The [receipt](results.json) separates the text each model returned from
the file that the compiler eventually executed. **Batching had the largest
effect on reported tokens.** These are small, local validation runs.

| Answer requested | Requests | Raw files passed | After formatting | Input tokens | Output tokens | Answer bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SPX file | 8 | 0/8 | 8/8 | 7,760 | 3,807 | 1,849 |
| AILANG file | 8 | 8/8 | 8/8 | 7,376 | 2,716 | 1,399 |
| SPX expression | 8 | n/a | 7/8 | 6,640 | 2,439 | 853 |
| SPX expression including retry | 9 | n/a | 8/8 | 7,489 | 2,693 | 965 |
| Four SPX expressions together | 2 | n/a | 8/8 | 2,473 | 1,979 | 747 |
| Four AILANG expressions together | 2 | n/a | 8/8 | 2,405 | 1,716 | 709 |

The first row reuses the exact earlier submissions. The SPX Project loader
requires canonical files. Every raw SPX answer failed that admission step.
The AILANG evaluator and strict bytecode VM accepted the raw AILANG files.
The two languages have different file admission rules. Expression runs
supply the signature and any helper locally, then format the file privately.

## Collection and costs

Claude Code 2.1.353 ran with an existing subscription, one turn, no tools,
an explicit system prompt and the Haiku and Sonnet aliases. The banks
retain model IDs, answers and usage. Each prompt is the adjacent text file.
See the [file](collection.json), [expression](expressions/collection.json)
and [batch](batch/collection.json) settings. Input counts include reported
cache reads and writes. Outputs include thinking. Bytes count returned UTF-8
text. Totals include CLI overhead and exclude the cost of the local tools.

The [Sonnet quotient answer](expressions/quotient.json) contained prose
and alternatives. We discarded neither the attempt nor its cost. After
observing that failure we tried [one formatting instruction](expressions/retry.txt).
The scorer requires exactly one structurally refused expression, an exact
parent digest and the same model for the retry. A wrong result, invalid
program that passed lexical admission, or provider error earns no retry.

The [SPX batch](batch/tasks.txt) and [AILANG batch](batch/ailang.txt)
each request four named lines. The AILANG prompt retains the parameter
width annotation `(i64)` and specifies the AILANG type `int`. Both
models received the same order within each language. An absent, empty or
duplicated task loses that cell. An unrecognized record invalidates the
batch. Every task remains in the denominator. The scorer charges one full
request per model per language. The two batch totals were 4,452 and 4,121
tokens. One generation per model cannot establish a typical cost or rank.

## Checks and replay

[compare.py](compare.py) runs each task against three public inputs, five
held out of the prompt and 32 more from boundary cases and a deterministic
seed. All 40 triples per task are distinct. A known good implementation must
pass every phase. A deliberately wrong one must pass the public examples
and fail both later phases on each lane. The sources and vectors are public
in Git. Prior model exposure is unknown.

Use a trusted absolute `SPX` compiler path, an absolute `AILANG` path to
the [v1.3.0 source revision](https://github.com/sunholo-data/ailang/tree/5fade6d04ff42a0e2058635d2369507913cd11bf)
release executable with the pinned digest, and a private absolute `TMPDIR`
on macOS with `sandbox-exec`. Run from the repository root with Python 3.11
or newer. No model access is required.

```sh
D=benchmarks/cross-language-v1/ailang/model-bank/suite/paired
python3 -I -B "$D/test_compare.py"
python3 -I -B "$D/compare.py" --compiler "$SPX" --ailang "$AILANG" --scratch "$TMPDIR" --verify "$D/results.json"
```

Omit `--verify` for a fresh local receipt. Exact replay requires the
recorded binaries, sandbox, machine and kernel identifiers and input
hashes. The recorded compiler was built directly from the branch sources
with rustc on the test host. The scorer assumes trusted local files and
checks hashes before and after the run. It refuses infrastructure failures
such as timeouts or excess output. AILANG results distinguish nonzero exits,
signals, unexpected stderr, unexpected output and wrong results.

To turn one expression into a checked candidate for these tasks, run

```sh
printf '%s\n' 'positive(positive(x) - positive(y)) + positive(z)' |
  python3 -I -B "$D/assemble.py" --compiler "$SPX" --scratch "$TMPDIR" --task compose
```

[assemble.py](assemble.py) emits the canonical file only after public
checks pass. The independent scorer runs the other inputs. These tools
accept only the specified expression vocabulary and task profiles.
