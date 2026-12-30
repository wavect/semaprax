# SEMAPRAX / Rattle paired lane

The [direct expression comparison](../../../docs/RATTLE-NINTH-REVIEW.md)
uses real Rattle executables and counts inputs for nine fixed programs.
The paired agent lane below has synthetic fixtures only. No provider trial has
been scored. The [local refresh sample](local-refresh.json) is a separate
SEMAPRAX measurement and cannot establish a comparative advantage.

Pins: Rattle `3237c1496bb7566637d2bacf51c67d8c984d4e56`, SEMAPRAX baseline
`6564903dd9403766048b794f196a21a1333908e1`.

The separate [arithmetic refinement experiment](../../../docs/RATTLE-TWENTY-SEVENTH-REVIEW.md#local-measurement)
compares two SEMAPRAX review commands on a change missed by boundary
sampling. It requires the optional solver and cached tokenizer.

[Two verified bodies for one byte-count contract](../../../docs/RATTLE-TWENTY-EIGHTH-REVIEW.md)
uses [ambiguity.py](ambiguity.py) with the same dependencies to compare
single-source search, an executable example and paired refinement.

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
  size, equivalent acceptance boundaries, a matching canonical qualification
  report digest and successful replay against the original worker evidence.
- **Latency.** A warm cell needs at least 30 samples before it gets p95 or a
  regression budget (p95 + 3 × 1.4826 × MAD). Samples where a milestone never
  appeared, timed out or had incomplete streams count against the 100 ms
  goal. Each warm stage also needs 30 paired observations to enter the
  ranking. Budgets use exact medians and floor once at whole microseconds.
  Real sequence results require 64-digit lowercase hexadecimal SHA-256
  values. A sequence verdict conveys no authority to publish an artifact. Bottlenecks are ranked within one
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
only on a provisioned worker against reviewed inputs. The deadline covers
input backpressure, output through EOF and process exit. Expiry stops the local
process group. Digests then describe only bytes collected up to cancellation.
A pending milestone pattern needs a line of at most 4 MiB including LF.
Use reviewed regexes because regex evaluation and process creation cannot
be interrupted by a pipe deadline. RSS is for the waited process as reported
by the host. A warm label alone cannot establish that a cache was populated.

## Not provided

- SEMAPRAX or Rattle reference sources, prompts and documentation bundles.
  Arm qualification therefore depends on receipts from a real worker.
- Provider usage capture. Receipts must already be redacted. The parser
  rejects obvious secret keys and values, but this check is not complete.
- Provisioning, containment, and automatic detection of solver starts or cache
  outcomes. These are recorded per cell when the operator observes them.
- Counterfactual measurement such as #1009, and integration with
  `docs/WORKFLOW-PROFILING-V1.md`.

## Brief feedback and MCP discovery

The [twenty-first review](../../../docs/RATTLE-TWENTY-FIRST-REVIEW.md)
covers the [JSON-RPC capture](local-brief-refresh.json) and
[MCP capture](local-mcp-refresh.json). Run these commands from
`benchmarks/cross-language-v1`. Token recount uses the locally cached
pinned `o200k_base` and `cl100k_base` vocabularies with tiktoken 0.12.0.

```sh
python3 -B -m unittest rattle.tests.test_receipt_identity rattle.tests.test_brief_refresh rattle.tests.test_mcp_refresh
python3 -I -B rattle/brief_refresh.py --recount rattle/local-brief-refresh.json
python3 -I -B rattle/mcp_refresh.py --recount rattle/local-mcp-refresh.json
```

The second recount also verifies the referenced JSON-RPC archive. Both
drivers check the previous batch's full edit frames and recompute receipt
digests from the inner JSON. The lightweight unit tests check corruption
and byte counts without requiring the vocabulary cache.

For fresh measurements set `OLD_SPX` to an absolute path for the twentieth
review binary with edit support and the previous tool catalogue. Set
`SPX` to the candidate with brief replies and the edit-only profile.
Use the same compiler version and fixtures as the control records.
The drivers deliberately fail if ordinary replies or old tool definitions
drift. Both print new records to stdout and leave the archives untouched.

```sh
python3 -I -B rattle/brief_refresh.py --compiler "$SPX"
python3 -I -B rattle/mcp_refresh.py --baseline "$OLD_SPX" --candidate "$SPX"
```

Each cost pair contains request and response counts in that order. The
MCP start cost includes initialization, the initialized notification,
discovery and initial status. The lookup charge is separate. The JSON-RPC
break-even count uses integer division for the valid edit only. The archived
calls include extra status reads to test recovery after a lost reply. They
are counted in the separate recovery total.

## Retained edit experiments

The [twentieth review](../../../docs/RATTLE-TWENTIETH-REVIEW.md)
compares full refresh with revision-bound byte edits (#1129) and times
the ordinary full refresh before and after the scalar linker change
(#1130). The [token record](local-edit-tokens.json) contains both
requests and one copy of each identical reply on synthetic Projects.
The [timing record](local-paired-scalar-refresh.json) uses the prior
candidate as its baseline. Both sets of commands run from
`benchmarks/cross-language-v1`. Supply absolute executable paths
for `OLD_SPX` and `SPX`, built with matching profiles. For the token
commands use a Python 3.11+ environment with `tiktoken` and the
repository's pinned `o200k_base` vocabulary already cached locally.
The recorded run used tiktoken 0.12.0. No model or remote service runs.

```sh
python3 -B -m unittest rattle.tests.test_edit_tokens rattle.tests.test_paired_refresh rattle.tests.test_service_io
python3 -I -B rattle/edit_tokens.py --recount rattle/local-edit-tokens.json
python3 -I -B rattle/edit_tokens.py --compiler "$SPX"
python3 -I -B rattle/paired_refresh.py --baseline "$OLD_SPX" --candidate "$SPX"
```

The offline unit tests use a byte counter to exercise corruption handling
without a vocabulary dependency. The separate `--recount` command computes
real token counts from all archived frames. Its columns are event, full
request tokens, edit request tokens and reply tokens. The live commands
print fresh JSON and leave the checked-in records untouched.

## Paired compiler refresh (#1125)

Run `python3 -I paired_refresh.py --baseline "$OLD_SPX" --candidate "$SPX"`
from this directory with two different absolute compiler paths and Python
3.11+. Both compilers stay resident for each Project. Only one request
runs at a time. One caller and 100 callers exercise the same helper.
The old compiler formats the temporary fixtures once before either
service opens them. All compared frames include the LF. A missing,
different or malformed reply fails the experiment before timing is scored.

The [review](../../../docs/RATTLE-NINETEENTH-REVIEW.md) describes the
[raw local measurements](local-paired-refresh.json), tool identities
and limitations. The offline unit tests recount summaries from recorded
observations. They cannot authenticate the original execution.

## Workspace response measurement (#1120)

The [checked refresh measurements](local-refresh-checked.json) use a shared
[client](service_io.py) for `refresh.py` and `edit_matrix.py`. Both count
serialization, exchange and validation, with project startup measured
separately. Each request gets a new ID and a 30-second deadline. A 4 MiB
client limit includes LF. A malformed edit must return the expected parse
diagnostic. An unrelated transport or workspace refusal aborts the run.
The client checks the revision fields against the receipt and request.
It does not independently replay the compiler proof or authenticate a server.

From this directory with an absolute `SPX` path, run each check separately.

```sh
python3 -I frame_cost.py --compiler "$SPX"
python3 -I refresh.py --compiler "$SPX"
python3 -I edit_matrix.py --compiler "$SPX" --smoke
```

[Frame extraction](local-frame-cost.json) uses the same captured bytes
for both readers. [Edit smoke data](local-edit-smoke.json) covers all
three projects. One measured edit per case is insufficient for a p95.
See the [review](../../../docs/RATTLE-EIGHTEENTH-REVIEW.md) for the timing
boundaries. The older tables below used a different client. In particular,
the original `refresh.py` stopped its timer before JSON decoding.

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

To replay a worker receipt offline, supply the report and its original input
separately. All paths below are chosen by the reviewer. No command from a
receipt runs during replay.

```sh
tool=benchmarks/cross-language-v1/rattle/run.py
python3 -I -B "$tool" recount "$TRIALS" --qualification "$REPORT" \
  --qualification-evidence "$RAW_QUALIFICATION"
```

The task manifest pins each canonical task definition including every
hidden case, plus the step, acceptance and protected-violation inventories.
The qualification report binds the exact task manifest and raw evidence
bytes. Recount checks the report against the digest in the trials, reruns
qualification and compares the complete canonical report including LF.
A missing input prevents a comparative claim. The ordinary offline recount
without a report remains available. Replay checks consistency. A reviewer
must still establish worker provenance, actual cache isolation and authority.

Each shared receipt reader accepts up to 4 MiB, 128 nested levels and
128 digits per JSON integer. Nonfinite numbers, unpaired surrogates and
duplicate keys are refused. Cache claims must be distinct canonical
absolute POSIX directories with neither path inside the other. The zero
memory placeholder is reserved for fixtures. Each trial ID must be unique,
and counters and positions must be integers.

## Paired edit and delivery measurements

Use Python 3.11+ and a prebuilt compiler. Run each experiment separately.
All times below are external monotonic wall times on a shared arm64 Mac.
The [service data](local-edit-matrix.json) binds the compiler and OS.
These development binaries predate the optional guarded transcript and
snapshot additions. Timing is excluded from canonical compiler output.

`python3 edit_matrix.py --compiler "$SPX"` creates one- and 100-caller
Projects plus the repository's three-file calculator. For each of six
replacements it records an independent fresh response, one warmup, and
30 retained responses. Fresh tuples contain setup, encoding and total
request microseconds. Retained tuples omit setup. The timer includes JSON
serialization and reading the complete reply. Each success matches the
fresh Project revision, workspace revision and image digest. Each malformed
edit matches the full fresh error. The second overlapping request is sent
before consuming the first reply. Its predecessor is malformed and cannot
advance the revision. Only the second result is used. Cache hits are
unavailable for this method. No solver runs during refresh.

| Retained feedback | One caller p50 / p95 ms | Calculator p50 / p95 ms | 100 callers p50 / p95 ms |
| --- | ---: | ---: | ---: |
| Comment | 13.279 / 15.014 | 56.959 / 60.327 | 508.089 / 526.246 |
| Body independent of add | 13.671 / 14.740 | 57.562 / 59.143 | 505.486 / 526.310 |
| Shared helper | 13.275 / 14.355 | 56.648 / 58.663 | 508.825 / 527.635 |
| Precondition | 14.406 / 15.832 | 57.798 / 67.205 | 508.608 / 527.689 |
| First syntax error | 0.319 / 0.368 | 0.452 / 0.627 | 1.416 / 1.486 |
| Repair | 13.976 / 15.050 | 57.629 / 62.035 | 507.981 / 529.652 |

All 180 samples in each smaller Project met 100 ms. Only 30 of 180 did
at high fanout, all syntax errors. The 100-caller valid refresh is the
largest retained delay here. Even a comment costs about the same as a
shared helper edit. Profile whole-image reconstruction first. This
comparison alone cannot isolate that phase. For a tested counterfactual
on the separate proof path see the [opaque reuse measurements](../../../docs/RATTLE-OPT-V1.md#paired-edit-latency).
Peak sampled group RSS was 288848 KiB. Per-cell review budgets in the raw
data use p95 plus three times the median absolute deviation scaled by 1.4826.

The ignored `selected_law_edit_times` test in the Workspace harness
uses explicit `SEMAPRAX_LAW_Z3` and `SEMAPRAX_LAW_Z3_VERSION` pins
(Z3 4.12.5). [Raw observations](selected-times.csv) include two warmups
then 30 pairs. The prebuilt daemon took 6347.157 ms to start and negotiate
the protocol. Each request includes framing. Every full decoded result
equaled a fresh CLI execution. This single-law policy delivers its complete
verdict and selected disposition in the same response. None grants
publication. A stale request reserved zero solver queries. Measured values
are host reservations. Actual process starts are unavailable. The daemon
retains no proof across edits. Sampled group RSS peaked at 149216 KiB.

| Body | Status p50 / p95 ms | Check p50 / p95 ms | Combined p50 / p95 ms | Fresh CLI p50 / p95 ms | Reserved queries |
| --- | ---: | ---: | ---: | ---: | ---: |
| Wrong | 119.215 / 134.891 | 266.710 / 296.377 | 390.555 / 424.723 | 606.356 / 634.480 | 3 |
| Repaired | 120.130 / 126.600 | 228.842 / 249.922 | 350.849 / 375.134 | 569.654 / 598.107 | 2 |

No selected-law timing here met 100 ms. Combined p95 review budgets are
469.865 and 404.153 ms respectively. The other three fixtures have no
installed law policy. The daemon cannot build executables, and refresh
cannot produce a strict proof. The sequence controls in `test_latency.py`
reject a selected success with a second required failure, missing fresh
results, and disagreements with fresh diagnostics.

`python3 cold_build.py --compiler "$SPX"` makes disposable copies and
performs one [cold native build](local-build.json) per repaired Project.
Time to ready / independently checked output was 84.864 / 470.002 ms,
123.300 / 314.326 ms and 724.917 / 1037.880 ms in table column order.
The oracle requires exact stdout (42, 42, 4200), empty stderr and successful
exit. Sampled peak was 106912 KiB. These are individual cold observations
with no warm build claims. No cross-host or language ranking follows.

## Paired edit latency on an opt-in optimized developer profile

[Agent refresh](agent_refresh.py) compares two CLI binaries built from the
same source. The [profile file](agent-profile.toml) inherits dev assertions
and overflow checking and uses optimization level 1, 256 codegen units,
no incremental builds, no debug information and no LTO. It changes no
default build. Use a private target directory in the same worktree and an
absolute private scratch directory on the SSD.

```sh
dir=benchmarks/cross-language-v1/rattle
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build --offline --locked -j1 -p semaprax --bin semaprax
cargo --config "$dir/agent-profile.toml" build --offline --locked -j1 -p semaprax --profile agent --bin semaprax
TMPDIR="$SSD_TMP" python3 -I -B "$dir/agent_refresh.py" \
  --dev "$CARGO_TARGET_DIR/debug/semaprax" --agent "$CARGO_TARGET_DIR/agent/semaprax" \
  > "$SSD_TMP/agent-refresh.json"
```

The driver checks the same valid, stale (`SPX-G530`) and recovery frames on
a separate 100-caller fixture. The existing [paired driver](paired_refresh.py)
also checks malformed-input refusal, warmup and 30 distinct shared edits
with alternating first sender for each size. Both profiles must return the
same bytes, advance revisions on success and preserve on-disk input. The
measurement includes service round-trip time and excludes the initial build.
This tests local scalar Project refresh. Other profiles, hosts and workloads
require independent measurements.

The [local replay](local-agent-refresh.json) used the same compiler sources
for both builds. With 100 callers the optimized profile met 100 ms in 30/30
pairs, down from a median of 413.555 ms to 73.739 ms. Its p95 was 80.014 ms
and the maximum was 92.255 ms. The unoptimized profile missed the goal in
30/30 trials. A one-caller edit moved from 12.528 ms to 2.526 ms at the
median. Building the optimized profile from a fresh target took 16m 10s
with one job. This is a build-time trade-off for repeated interactive use.

## Local graph review measurements

[Graph updates](graph_updates.py) compares two 257-function checked module
pairs. In one pair, 128 callers share a change. In the other, each caller
has a different witness. The script also measures two isolated traversals
on synthetic graph inputs. It checks the complete impact receipt, original
brief, capability path and topology result digests against the supplied
baseline. Within the candidate run it expands the compact replies and
compares their bytes with the named versions.

Run from the repository root with an absolute compiler path in `SPX`.
Use a fresh private directory on the SSD for `PROBE` and the same Python
environment and local token cache as in the retained edit experiments.
Only use trusted code for `--review-dir`. Python imports modules from it.

```sh
bench=benchmarks/cross-language-v1/rattle/graph_updates.py
git archive b801684d6 scripts/graph_review | tar -xf - -C "$PROBE"
python3 -I -B "$bench" --compiler "$SPX" \
  --review-dir "$PROBE/scripts/graph_review" > "$PROBE/before.json"
python3 -I -B "$bench" --compiler "$SPX" --baseline "$PROBE/before.json"
```

See the [review](../../../docs/RATTLE-TWENTY-FOURTH-REVIEW.md) for the
input shapes and measurement boundaries. The [editor benchmark](editor_updates.py)
has its own [reproduction steps](../../../docs/RATTLE-TWENTY-THIRD-REVIEW.md#reproduce-locally).

### Indexed reverse context on the shared helper

The [capture and offline recount](indexed-context-tokens.json) covers 12
invocations of the CLI at [31f1cb965](https://github.com/wavect/semaprax/actions/runs/52129051649/job/161191335254).
Each directory and manifest pair must agree byte for byte. Expansion of
indexed edge endpoints must reconstruct the ordinary response, including
the truncated frontier. The capture step succeeded in a job with separate
test failures. This comparison is between two SEMAPRAX transports.

| Callers | Directory command + stdout bytes, v1 → indexed | cl100k_base | o200k_base |
| ---: | ---: | ---: | ---: |
| 1 | 1052 → 1019 | 349 → 340 | 357 → 348 |
| 16 | 3955 → 3278 | 1189 → 1015 | 1244 → 1070 |
| 100 | 20340 → 16052 | 5887 → 4789 | 6194 → 5096 |

The separate command frame includes the extra ten bytes and two tokens for
` --indexed`. Each frame includes its final LF. Costs exclude a decoder,
subsequent requests, provider accounting and execution time. Recount with
the pinned offline tokenizers from the repository root.

```sh
R=benchmarks/cross-language-v1/rattle
python3 -IB "$R/indexed_context.py" --recount "$R/indexed-context-tokens.json" | cmp - "$R/indexed-context-tokens.json"
```

## Tagged answers

The [scalar prefix review](../../../docs/RATTLE-TWENTY-EIGHTH-REVIEW.md)
asks whether another count would pass the same contract. The
[AILANG comparison](../../../docs/AILANG-THIRTY-SIXTH-REVIEW.md) checks
functions over tagged values. Combining those questions gives a new
SEMAPRAX test. Can the contract permit a different case or payload even
when every function passed verification?

[Run the checker](../../../scripts/graph_review/VERIFY-CONTRACTS.md#check-for-a-second-variant-answer)
or reproduce both observations with [variant_unique.py](variant_unique.py).
Use a private scratch directory, an absolute compiler path, a Python
environment with Z3 5.5.0.0 and one with tiktoken 0.12.0 and the pinned
local vocabulary. Set `TIKTOKEN_CACHE_DIR` to that cache.

```sh
"$TOKEN_PYTHON" -IB benchmarks/cross-language-v1/rattle/variant_unique.py \
  --compiler "$SPX" --proof-python "$PYTHON" --scratch "$TMPDIR"
```

| Some guarantee | Decision | Source tokens | Full tokens | Verified verdict tokens | Verdict bytes |
| --- | --- | ---: | ---: | ---: | ---: |
| `n == x` | Ambiguous at zero | 233 | 2,383 | 112 | 350 |
| `n == x && x != 0` | Unique | 238 | 2,346 | 106 | 345 |

Local arm64 macOS measurement with cached compiler SHA-256
`9e42ffeed496ce8291851722d920187dafa83d1de8011d0edf0440b9831e1084`.
Each verdict required a byte-exact replay of the full receipt. Counts
use `cl100k_base` on complete UTF-8 bytes including digests. The verdict
omits the witness. These numbers measure response size for two SEMAPRAX
contracts. Neither Rattle nor AILANG ran in this experiment.

## Grouped variant cases

Can a shorter match keep the same guarantees? The
[classifier](../../../scripts/graph_review/variant-groups.spx) groups
Red, Green and Blue under one guard. Its postcondition names each color
separately. The [measurement](variant_groups.py) expands the group in a
private copy and formats all inputs with the same compiler. Each correct
module proved six obligations across the classifier and its caller.
Changing only the Green arm from 1 to 2 failed the classifier's guarantee
for Green with the flag set. A fresh interpreter wrapper reproduced it.

Use the [environment above](#tagged-answers) with both encodings cached.

```sh
"$TOKEN_PYTHON" -IB benchmarks/cross-language-v1/rattle/variant_groups.py \
  --compiler "$SPX" --proof-python "$PYTHON" --scratch "$TMPDIR"
```

| Canonical input | Source bytes | Source tokens | Full receipt tokens | Verified verdict tokens |
| --- | ---: | ---: | ---: | ---: |
| Shared guard | 694 | 211 | 2,118 / 2,139 | 89 / 90 |
| Separate guards | 760 | 226 | 2,108 / 2,130 | 98 / 98 |
| Wrong Green arm | 760 | 226 | 2,691 / 2,728 | 106 / 109 |

The [local arm64 macOS record](variant-group-tokens.json) binds each
source, compiler graph, full proof report and verified verdict. Counts
use cl100k_base then o200k_base, including digests and final newlines.
Source counts agreed across encodings. Grouping saved 15 input tokens.
The two successful full reports each used 4,829 bytes and their verdicts
each used 293 bytes. Different digests can change token counts even when
byte counts match. Each verdict required exact replay. These are
SEMAPRAX source and response sizes. No competing compiler ran here.

## Tagged word results

A guarantee can fix the tag and still leave a payload ambiguous. The
[low-byte function](../../../scripts/graph_review/variant-words.spx)
always returns `Some` with the low eight bits of its signed input. The
first guarantee allows either those bits or zero. The second requires
those bits exactly. Removing the second guarantee leaves the same body
and both functions still prove. For input 191 the concrete evaluator
reproduced `Some(191)` and accepted `Some(0)` under the weaker contract.
The exact contract rules out any second result for every signed input.

Use the [environment above](#tagged-answers) with both encodings cached.

```sh
"$TOKEN_PYTHON" -IB benchmarks/cross-language-v1/rattle/variant_words.py \
  --compiler "$SPX" --proof-python "$PYTHON" --scratch "$TMPDIR"
```

| Guarantee | Source tokens | Full bytes | Full tokens | Verdict bytes | Verdict tokens |
| --- | ---: | ---: | ---: | ---: | ---: |
| Exact | 196 | 5,179 | 2,256 / 2,278 | 347 | 114 / 114 |
| Allows zero | 158 | 5,226 | 2,269 / 2,294 | 352 | 113 / 115 |

The [driver](variant_words.py) formats private copies, checks the
alternative independently against the low byte, and requires byte-exact
replay before counting a verdict. The [local macOS record](variant-word-tokens.json)
includes the compiler digest, graph identities and full witness. Token
counts cover the complete UTF-8 output in cl100k_base then o200k_base.
The compact verdict omits the witness. This measures SEMAPRAX response
size only. No competing compiler ran here.

## Recursive answers

The [Rattle review](../../../docs/RATTLE-TWENTY-EIGHTH-REVIEW.md) asked
whether a contract determines a single result. Apply that question to the
[tagged countdown](../../../docs/AILANG-THIRTY-SIXTH-REVIEW.md) using
the [shift version](../../../scripts/graph_review/variant-bit-countdown.spx).
A single Boolean in the postcondition decides whether Idle may become
Tick(0). Both versions prove the function and its caller by induction.
The weaker version permits two answers for Idle. This is a difference
in the promises a caller can use. The executable body stays identical.

```sh
"$TOKEN_PYTHON" -IB benchmarks/cross-language-v1/rattle/recursive_answers.py \
  --compiler "$SPX" --proof-python "$PYTHON" --scratch "$TMPDIR"
```

| Contract | Source tokens | Full bytes | Full tokens | Verdict bytes | Verdict tokens |
| --- | ---: | ---: | ---: | ---: | ---: |
| Preserves Idle | 305 | 5,772 | 2,447 / 2,473 | 348 | 108 / 109 |
| Also allows Tick(0) | 305 | 5,982 | 2,509 / 2,540 | 353 | 115 / 117 |

The [driver](recursive_answers.py) formats both private copies, checks
the answer pair and verifies each full receipt before counting tokens.
The [local record](recursive-answer-tokens.json) includes the compiler
and graph digests and both proposed results. Counts use tiktoken
0.12.0 with cl100k_base followed by o200k_base. The verdict omits the
pair and binds the full receipt. This measures local SEMAPRAX report
size. No competing compiler ran in this experiment.
