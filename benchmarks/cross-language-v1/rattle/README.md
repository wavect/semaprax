# SEMAPRAX / Rattle paired lane

The paired lane has synthetic fixtures only. No Rattle or provider trial has
been scored. The [local refresh sample](local-refresh.json) is a separate
SEMAPRAX measurement and cannot establish a comparative advantage.

Pins: Rattle `3237c1496bb7566637d2bacf51c67d8c984d4e56`, SEMAPRAX baseline
`6564903dd9403766048b794f196a21a1333908e1`. Everything is Python stdlib.

## Contents

| Path | Role |
| --- | --- |
| `tasks.json` | Three frozen paired tasks: domains, overflow rule, allowed edits, immutable surface, common-property meanings, hidden cases, seeded mutants |
| `tasks.py` | Python oracles that check each task is self-consistent before any arm is scored |
| `qualify.py` | Lane admission from a worker environment receipt, plus per-arm reference qualification |
| `recount.py` | Recount of all attempts divided by independent acceptances, with paired differences |
| `latency.py` | External monotonic timer, p50/p95 summaries, stale-result and publishability rules |
| `run.py` | CLI that prints canonical JSON. Exit 2 is a refusal, exit 1 is a `compare` mismatch |
| `fixtures/` | `qualification`, `trials` and `latency` fixtures, all `evidence_class: fixture` |

## Tasks

| Task | Kind | Domain | Overflow |
| --- | --- | --- | --- |
| `bounded-scalar-classifier-v1` | implement | `x` in [-1000, 1000] | no arithmetic |
| `off-by-one-repair-v1` | repair under an immutable contract | `n` in [0, 10000] | checked u32; a trap is a failure |
| `pure-helper-optimize-v1` | optimize a helper that has two callers | `n` in [0, 1000] | checked u32; worst intermediate is 2003001000 |

The spec check runs for every task. It confirms that each hidden case matches
the reference, that the independent spec is trap-free across the whole domain,
that the reference agrees with the spec, and that every seeded mutant fails at
least one hidden case. The reference/spec comparison covers the whole domain
except for `off-by-one-repair-v1`, where it checks only both ends (0..200 and
9950..10000); `reference_check_exhaustive` reports which case applies.

## Rules enforced

- **Lanes.** A lane is available only on a disposable, explicitly provisioned
  x86-64 Linux worker with network and credentials disabled. It also needs
  pinned commits, recorded hardware, flags, proof tools, per-step commands, an
  isolated cache, reviewed input digests and `prerequisites: ok`. If any of
  these is missing, the lane is recorded as `unavailable`.
- **Arm qualification.** An arm qualifies only when full verification, binary
  execution and independent acceptance all pass, every hidden case passes,
  every seeded mutant is rejected, and both the `common_properties` and
  `artifact_assurance` columns pass. The two columns are reported separately.
  A passing focused check without a passing full verification is reported as
  `development_check_only`.
- **Property meanings.** If an arm states a common property with a meaning
  that differs from the frozen one, the task's comparison is `refused`.
- **Refused trials.** The recount stops with an error for duplicated usage
  receipts or trials, warm work counted as cold (or cold work labelled warm),
  dropped trials or attempts, attempts made after an acceptance, retry-budget
  overruns, and unbalanced order. It also stops when an `accepted` trial lacks
  full verification, binary execution, independent acceptance or a rejected
  mutant, or has a protected violation (skipped proof, changed precondition,
  weakened claim, omitted case, changed oracle, or an edit outside the
  allowed area). A trial whose receipts show an acceptance cannot be marked
  `rejected` or `timeout`.
- **Accounting.** Totals include every attempt of every trial, including
  failed, timed-out and excluded ones, divided by independent acceptances. A
  counter missing from any attempt is `unknown`. Zero acceptances gives
  `undefined`. Provider, estimate and tokenizer-proxy counts are kept apart
  and never added together. Uncertainty uses Wilson intervals for success
  rates and a seeded bootstrap for paired means.
- **Comparative claims.** A comparative claim needs all of the following:
  `evidence_class: real`, `authorized_real_trials`, the preregistered sample
  size, equivalent acceptance boundaries, and a matching qualification report
  digest with `scoring_admitted`.
- **Latency.** A warm cell needs at least 30 samples before it gets p95 or a
  regression budget (p95 + 3 × 1.4826 × MAD). Samples where a milestone never
  appeared count against the 100 ms goal. Bottlenecks are ranked within one
  host document only. Results for stale generations are dropped even if they
  arrive first. Only a `complete` check with every required law passing is
  publishable. Every sequence is compared with a fresh-process result.

## Commands

From the repository root:

```sh
python3 -I -m unittest discover -s benchmarks/cross-language-v1/rattle/tests -t benchmarks/cross-language-v1
python3 -I benchmarks/cross-language-v1/rattle/run.py qualify --evidence benchmarks/cross-language-v1/rattle/fixtures/qualification.fixture.json
python3 -I benchmarks/cross-language-v1/rattle/run.py recount benchmarks/cross-language-v1/rattle/fixtures/trials.fixture.json > recount-a.json
python3 -I benchmarks/cross-language-v1/rattle/run.py latency benchmarks/cross-language-v1/rattle/fixtures/latency.fixture.json
python3 -I benchmarks/cross-language-v1/rattle/run.py compare recount-a.json recount-b.json   # second-host replay
python3 -I benchmarks/cross-language-v1/rattle/run.py time SPEC.json   # executes SPEC argv; worker only
```

`time` runs the spec's absolute `argv` `repeats` times. It uses only the
spec's explicit `env` and `cwd` and a required timeout. It records
`time.monotonic_ns` offsets for the first line that matches each milestone
regex, plus exit status, stream digests and peak RSS from `os.wait4`. Run it
only on a provisioned worker against reviewed inputs.

## Not provided

- SEMAPRAX or Rattle reference sources, prompts and documentation bundles.
  Arm qualification therefore depends on receipts from a real worker.
- Provider usage capture. Receipts must already be redacted. The parser
  rejects obvious secret keys and values, but this check is not complete.
- Provisioning, containment, and automatic detection of solver starts or cache
  outcomes. These are recorded per cell when the operator observes them.
- Counterfactual measurement such as #1009, and integration with
  `docs/WORKFLOW-PROFILING-V1.md`.

## Local edit latency experiment (#1021)

With Python 3.11+ and a previously built compiler, run a single local lane
on a provisioned host with room for two compiler processes.

```sh
python3 -I benchmarks/cross-language-v1/rattle/refresh.py --compiler "$SPX"
```

One warmup and 30 measured edits change a shared helper in the calculator
Project. Alternate which session receives the edit first. Require identical
Project and workspace revisions and image digests on fresh and retained
sessions for every edit. The retained session advances from the preceding
revision. Each fresh session starts from the original Project.

| Component | Median ms | p95 ms | Under 100 ms |
| --- | ---: | ---: | ---: |
| Fresh setup | 542.009 | 654.411 | 0/30 |
| Fresh setup and refresh | 614.458 | 745.272 | 0/30 |
| Fresh refresh alone | 69.745 | 88.786 | 30/30 |
| Retained refresh | 67.479 | 78.692 | 30/30 |

On this shared development Mac, setup accounts for most of the delay.
Retention saves that cost. The observed p95 difference between refresh
operations alone is much smaller. The proposed retained regression budget
of 87.178 ms comes from this sample. Repeat on controlled hosts before
setting a threshold. The [raw observations](local-refresh.json) include
warmup, serialization, round trip and tool identity. These timings end at
workspace feedback. They exclude proof, independent acceptance and builds.

## Paired qualification replay

[Qualification](fixtures/qualified.fixture.json) and [recount](fixtures/recount.fixture.json)
are the frozen outputs of the two commands above. On
[an independent Linux runner](https://github.com/wavect/semaprax/actions/runs/50524912733)
each reproduced byte for byte from the same raw synthetic inputs as on
arm64 macOS. This qualifies the offline accounting experiment only. The
real Rattle lane is unavailable without a reviewed tool image, matched
reference solutions, isolated caches and authorization for real trials.
Running `qualify` without `--evidence` reports these lanes as unavailable.
No fixture admits scoring. A future real comparison requires separate
preregistration and authorization.
