# Finite boundary campaign

Use the [pairwise sampler](PAIR_TRIALS.md) for a short run. Choose this
opt-in campaign when you need every feasible tuple of the boundary grid.
It limits each function to four parameters and 625 vectors, and each
module to 16 functions and 1,024 vectors. It checks the complete plan
before starting any interpreter. It runs one subprocess per feasible
vector, sequentially in chunks of at most 16. A full replay costs another
pass. Even a small function can take minutes.

Use the same pinned Python environment and Z3 as the sampler. Supply
absolute paths to a trusted compiler, source and existing private scratch
directory. The receipt is written to standard output, including when a
trial fails.

```sh
set -- --compiler "$SPX" --source "$SOURCE" --scratch "$SCRATCH"
python3 -I -B scripts/graph_review/pair_campaign.py "$@" > "$FULL"
python3 -I -B scripts/graph_review/pair_campaign.py "$@" --verify "$FULL" --compact
```

The full receipt binds source, checked graph, compiler and implementation
tools. Replay reruns the campaign and compares the full receipt byte for
byte, including its final LF. The compact response gives the full digest,
assignment and target counts, failed calls and indeterminate witnesses.
Use `--max-bytes` to cap the chosen response. The full report must fit
the repository report limit even for compact output.

## Run a grid with one compiler process

On Unix, build the [comparison worker](INCREMENTAL.md#keep-the-comparison-compiler-resident).
Supply its absolute path for both modes. Keep the executable and scratch
directory private. Ordinary release binaries lack this review protocol.

```sh
set -- --compiler "$WORKER" --source "$SOURCE" --scratch "$SCRATCH"
python3 -I -B scripts/graph_review/resident_campaign.py "$@" > "$FULL"
python3 -I -B scripts/graph_review/pair_campaign.py "$@" --verify "$FULL" --compact
python3 -I -B benchmarks/cross-language-v1/vera/resident_trial.py \
  --compiler "$WORKER" --scratch "$SCRATCH"
```

The resident command starts one worker, requests one graph and checks
one interpreter reply per feasible vector. Startup, framing, sequence,
binary, count or shutdown failures refuse the run without a cold retry.
Either mode can replay a full receipt from the other with the same compiler.
The benchmark runs the fixed Vera/Intent fixture with a fresh worker on
each side of a one-shot campaign. It times generation and both encodings,
checks byte equality and independently checks the expected grid and costs
with tiktoken 0.12.0. Timings and transport pins live outside the replayable
receipt. A detected contract failure gives exit 3 for the campaign commands
and is an expected observation in the benchmark.

## What coverage means

Integers use the i64 minimum, −1, 0, 1 and the i64 maximum. Booleans use
false and true. A zero-argument function has one empty vector. A safely
false precondition excludes that vector. An unsafe or undecidable
precondition makes the vector unknown. Calls run only after independent
screening of the ordered preconditions. Each returned interpreter
envelope must match the source, revision, target and arguments.

`target_counts` includes the domain and all projections through strength
four. A target is grid-feasible when at least one feasible vector matches,
grid-excluded when all matches are excluded, and grid-unknown otherwise.
A grid-excluded target might still have witnesses outside the grid.

| Exit | Meaning |
| --- | --- |
| 0 | Every function had a feasible sample, all screening was conclusive and every feasible vector returned. |
| 3 | An interpreter failure was observed. This takes precedence over incomplete results. |
| 4 | Unsupported function, unknown screening or no feasible vector for a function. |
| 2 | Refused input, drift, byte budget, replay mismatch or execution error. |

The [paired experiment](../../benchmarks/cross-language-v1/vera/campaign_trial.py)
runs the existing Vera and Intent fixture twice and checks every tuple,
the exact contract failure and response costs. Run it with
`--compiler "$SPX" --scratch "$SCRATCH"` and cached tiktoken 0.12.0
encodings. Complete grid coverage makes no claim about values between
boundaries.
