# Bend 2 law benchmark (v1)

## LAW16 unified replay and fresh capture

See [LAW16-AC1-REPRODUCIBILITY.md](LAW16-AC1-REPRODUCIBILITY.md) for the
complete retained-review, fresh-capture, and specialized-cell sequence. It
labels offline capsule authentication separately from commands that physically
rerun a route.

`law16_replay.py` provides retained review, fresh capture, and fresh-capsule
review modes. Retained mode is an offline integrity and
semantic replay of existing receipts; it re-renders the LAW16 report, verifies
the v2 guarded-i64 profile, the Bend all-finite-U32 sort proof, the LAW15 Lean
capsule, and the bounded-balance agent capsule when its complete raw artifact
set is present, and records digests for the retained raw evidence. A missing
artifact marks that cell incomplete and returns failure. It does not re-run a
tool or reproduce execution time:

```sh
python3 benchmarks/bend2-law-v1/law16_replay.py \
  --verify-retained \
  --output-dir /secure/local/law16-retained-replay
```

Fresh capture delegates to the existing per-route runners. It requires a local
pin file based on [`law16-replay-pins.example.json`](law16-replay-pins.example.json).
The exact pinned Bend checkout, Bun, SEMAPRAX executable, Z3, `clang`, Lean,
prebuilt Lean test binary, and cached BendTT kernel must exist and match their
SHA-256 values. Bend source must be clean at the pinned commit. The supplied
SEMAPRAX source commit is caller-declared and is not a build attestation. No
Cargo build is run. Fresh capture writes new raw output and a digest inventory
under a new directory:

```sh
python3 benchmarks/bend2-law-v1/law16_replay.py \
  --execute --pins /secure/local/law16-replay-pins.json \
  --output-dir /secure/local/law16-fresh-capture
```

Each route also retains its command receipt, including failures and timeouts.
Timeouts keep partial stdout/stderr, a null exit status, and the exact timeout
budget. An interrupted sequence reports `failed_closed` and inventories its
retained output; no partial route is promoted to successful evidence.

This executes seven non-agent routes: Boolean ordinary checking, Boolean
verdict/Z3, peak RSS, guarded-i64 balance/sort and domain controls, guarded-i64
balance source proof, Bend universal U32 sort proof, and the supplemental
LAW15 Lean profile. The guarded-i64 control run is a
supplemental route and does not admit the original checked-u32 manifest. The
Bend proof establishes universal U32 sort laws for its exact Bend source; it
has no matching `law16.*` SEMAPRAX source certificate or timing comparison.
The LAW15 Lean profile is likewise a distinct, Bend-incomparable source proof.
The retained bounded-balance ten-pair trial is re-authenticated, not rerun.
Its complete raw artifact set is now retained and passes offline replay.

The Boolean nine-pair continuation (with retained pilot ordinal 1 as the tenth
pair) makes new Codex calls and is deliberately excluded by default. Request
it explicitly with `--include-agent-campaign`; the pin file must then also
contain a SHA-pinned `tools.codex` executable. The replay passes that exact
executable path to every trial; its other paths must match the runner's fixed
local Bend/Bun/SEMAPRAX/Z3 paths:

```sh
python3 benchmarks/bend2-law-v1/law16_replay.py \
  --execute --pins /secure/local/law16-replay-pins.json \
  --include-agent-campaign \
  --output-dir /secure/local/law16-fresh-capture-with-agents
```

This flag runs nine fresh pairs; it does not replace the pilot or turn one
campaign into ten new trials. All modes preserve failed/incomplete status and
publish no winner.

The separate [Claude Boolean campaign plan](fixtures/law16-claude-boolean-campaign-plan-v1.json)
freezes 10 matched pairs against Claude Haiku 4.5, Claude Code CLI 2.1.289,
the fixed buggy source and attack fixtures, a requested $0.03 per-call limit,
and a $0.60 planned total ceiling. Its runner uses fresh empty directories, disabled tools, structured
responses, and independent Bend verdict/SEMAPRAX Z3 replay. It retains
sanitized provider events with token and monetary cost fields; failed trials
stop the campaign. The earlier successful one-pair pilot predates this frozen
plan and is not one of its 10 pairs. Run it only with pinned local tools:

```sh
python3 benchmarks/bend2-law-v1/law16_claude_boolean_campaign.py \
  --output /absolute/new-claude-campaign --first 1 --last 10 \
  --claude /absolute/pinned-claude --bend-root /absolute/pinned-bend \
  --bun /absolute/pinned-bun --semaprax /absolute/pinned-semaprax \
  --z3 /absolute/pinned-z3 --max-cost-usd 0.03
python3 benchmarks/bend2-law-v1/law16_claude_boolean_campaign.py \
  --review /absolute/new-claude-campaign
```

The [retained first campaign](evidence/law16-claude-campaign-stopped-v1/summary.json)
authenticated four matched pairs, then stopped on the fifth Bend trial after
Claude Code charged $0.039957 and reported budget exhaustion. Its total
provider-reported charge was $0.151974. The CLI's requested per-call limit was
not a hard monetary bound in that attempt; the overrun is retained as an
adverse result rather than treated as an admitted trial.

The [revised frozen plan](fixtures/law16-claude-boolean-campaign-plan-v2.json)
keeps the same 20 task identities and model but requests $0.06 per call and
allows failed trial outcomes to remain in the 10-pair campaign. Its planned
total ceiling is $1.20. A provider rate limit pauses the campaign; use the
same output directory with `--resume` after the limit resets. This is a new
configuration and its outcomes are never pooled with the first campaign:

```sh
python3 benchmarks/bend2-law-v1/law16_claude_boolean_campaign.py \
  --plan benchmarks/bend2-law-v1/fixtures/law16-claude-boolean-campaign-plan-v2.json \
  --output /absolute/new-claude-campaign-v2 --first 1 --last 10 \
  --claude /absolute/pinned-claude --bend-root /absolute/pinned-bend \
  --bun /absolute/pinned-bun --semaprax /absolute/pinned-semaprax \
  --z3 /absolute/pinned-z3 --max-cost-usd 0.06
```

The [completed v2 campaign](evidence/law16-claude-campaign-twenty-v2/summary.json)
retains all 20 trial outcomes across ten matched pairs. Nineteen trial
candidate/attack routes passed; ordinal 6's Bend candidate failed verdict
because it supplied an invalid proof term. Nine pairs are fully admitted.
Provider-reported cost totaled $0.291235, with input/output token events for
every trial. The failure stays in the aggregate and no route winner is claimed.

The retained [unified fresh capture](evidence/law16-unified-fresh-v1/replay-status.json)
completed six non-agent routes: Boolean ordinary checking, Boolean verdict/Z3
candidate and attack checking, peak RSS, guarded-i64 balance/sort controls,
Bend universal U32 sort proof, and the supplemental LAW15 Lean list proof.
The bounded-balance agent capsule was replayed offline; no new agent turn ran.
The earlier [failed attempt](evidence/law16-unified-fresh-pin-failure-v1/replay-status.json)
retains the digest-prefix integration failure after the first three routes.
Its failure is not a semantic rejection or successful full capture.

Authenticate the copied successful capsule without its original temporary
directory or installed benchmark tools:

```sh
python3 benchmarks/bend2-law-v1/law16_replay.py \
  --verify-fresh benchmarks/bend2-law-v1/evidence/law16-unified-fresh-v1 \
  --output-dir /secure/local/law16-fresh-review
```

The review binds every retained artifact, the command receipts, tool pins,
and existing semantic route checks. The RSS review binds sample commands to
their recorded provenance, so copying a capsule does not require rewriting
historical command paths. These observations do not establish a quiet host or
cache isolation. This retained capsule is historical and does not include the
later guarded-i64 balance SMT source-proof route; the current `--execute`
sequence reruns it as the seventh non-agent capture. The optional live agent
continuation remains a provider-backed opt-in. The original checked-u32 cells
remain unsupported.

This is the reproducible benchmark harness for issue #392. It records a
comparison only when a local command file pins both checked-out source trees,
their exact commits, tools, and commands. The committed manifest pins Bend 2
at `947db722640c86247849343657bf2f7ef01cb7f1` and forces
`BEND_NO_TELEMETRY=1` for every execution.

Run an admitted 30-repetition trial on a quiet host with a local command file:

```sh
python3 benchmarks/bend2-law-v1/run.py \
  --commands /secure/local/bend2-commands.json \
  --output /secure/local/bend2-result.json
```

The command file follows [`commands.example.json`](commands.example.json). It
is deliberately not committed because executable paths, the exact SEMAPRAX
commit, hardware/OS, toolchain and dependency identities, backend, flags, and
fixture digests are host inputs. The runner refuses a missing or drifted Git
identity, records every raw warm sample plus output digests, labels smaller
runs as pilots, and never emits a winner field.

For each of the six cells, it separately executes `bend_normal`,
`bend_verdict`, `semaprax_smt`, `semaprax_lean`, and `semaprax_runtime`.
Every path must reject the cell's law-gaming attack before its timing is
accepted. Thus an empty sort cannot pass a sorting cell and a no-op transfer
cannot pass a balance cell. Numeric domains are declared per cell; a command
file must not substitute Bend `Nat` semantics for the declared checked `u32`
domain.

The scalar-contract cell is a matched microcell: it uses total Boolean
negation, where both languages have the same two-value domain. It remains
unexecuted until a pinned Bend toolchain and local fixture drivers are supplied.
Every command receives its canonical fixture path through `{fixture}` and the
requested `success` or attack case through `{case}`. This prevents a local
driver from timing an unbound substitute. The other five cells retain their
checked-`u32` domain and remain unavailable until SEMAPRAX has an equal `u32`
surface; they cannot be replaced with an `i32` benchmark.

The local command file also declares the exact numeric domains each execution
path can run. The runner records that declaration separately for ordinary
Bend, Bend `--verdict`, SEMAPRAX SMT, external Lean, and SEMAPRAX runtime.
It refuses a cell before invoking its command when that path lacks the cell's
exact domain: an `i32 checked` declaration cannot run a `u32 checked` cell.
The example keeps the unprovisioned SMT and Lean routes empty and only marks
the SEMAPRAX runtime route as Boolean-capable, so these declarations are not
claims that an external tool executed.

`fixtures/` is the committed language-neutral source-input corpus: every cell
has one accepted witness and one rejected attack witness, and their digests
are bound into the result. The current SEMAPRAX scalar surface has no `u32`
type (it admits `i32`, `i64`, and `u8`), while Bend uses `U32`; an `i32`
substitute would narrow the domain and is therefore not presented as an equal
source fixture. The pinned Bend source used for the Boolean smoke route does
not supply matched checked-`u32` source/proof files or a runnable six-cell
command configuration; those remain explicitly unavailable.

Before executing any path, the runner validates the canonical equal-spec
controls in the fixture corpus. The scalar cell requires exact Boolean
negation; balance requires both conservation and the requested debit/credit;
sorting requires both sortedness and permutation with multiplicity; refactoring
requires the same observed result; the agent edit retains its declared law; and
the incremental cell records rechecking `core` while reusing only `api`.
The corresponding mutants are rejected as weakened postconditions, no-op
transfer, empty sort, dropped refactor law, removed agent law, and stale cache
reuse. These are fixture checks, not tool execution evidence. The [project incremental admission review](evidence/law16-project-incremental-admission-v1.json) additionally binds the exact stale-cache negative control, the checked-`u32` parser receipt, and the limits of the retained `project-proof-check` source-obligation route. All five
checked-`u32` cells remain unavailable until both languages have matched
executable source and proof routes; this validation never substitutes `i32`.

The separate [three-module incremental capsule](evidence/law16-project-incremental-cell-v1/result.json)
executes two exact compiler tests on `examples/calculator-project`: a body edit
reparses `core` and reuses `app` and `tests`, while a provider-signature edit is
rejected on both warm and cold paths. Its raw streams and source/test-binary
hashes are retained. This is local SEMAPRAX cache behavior, not a matched Bend
incremental route, large-project benchmark, or timed comparison. Reproduce it
with a test binary compiled from the recorded source commit:

```sh
python3 benchmarks/bend2-law-v1/law16_project_incremental_cell.py \
  --test-binary /absolute/semaprax-lib-test-binary \
  --source-commit 1059e175671bafc2ad497d8a0a50d6c013184842 \
  --output /absolute/new-project-incremental-capsule
```

The [matched Boolean Project edit capsule](evidence/law16-boolean-project-edit-v1/result.json)
records a provider-body edit and provider-signature refusal across a four-source
SEMAPRAX Project and three-module Bend import closure. It retains 30 ordinary
checker process samples for each before/after lane and separate Bend verdict
checks. Review the input hashes, exact commands, and raw outcomes offline with:

```sh
python3 benchmarks/bend2-law-v1/law16_boolean_project_edit.py \
  --review benchmarks/bend2-law-v1/evidence/law16-boolean-project-edit-v1
```

This supplemental Boolean profile does not admit the original checked-`u32`
cell or measure cross-language incremental reuse. The capture command and tool
pins are in [the reproducibility record](LAW16-AC1-REPRODUCIBILITY.md).

The harness records local evidence only. It does not provision tools, clone
repositories, generate source fixtures, publish results, or make a
superiority claim. Unimplemented fixture/tool combinations remain
`unavailable` in the result rather than a favorable score.

## Transparent report

Render a reviewable report from a completed, failed, or unavailable benchmark
receipt with:

```sh
python3 benchmarks/bend2-law-v1/report.py \
  --benchmark-result /secure/local/bend2-result.json \
  --output /secure/local/bend2-report.json
```

The report binds the exact input receipt, manifest, command, and fixture
digests; retains the raw warm samples and their per-path p50, p95, mean,
range, and population standard deviation; carries every law-gaming result;
and lists the local execution trust boundary. It never merges the ordinary
Bend checker, Bend verdict kernel, SEMAPRAX SMT, external Lean, or SEMAPRAX
runtime into a score. Failed, timed-out, and unavailable routes remain visible
nonresults, and the report cannot emit a winner or superiority claim.

The deterministic no-tool input receipt is useful for review before a local
toolchain run:

```sh
python3 benchmarks/bend2-law-v1/fixture_receipt.py \
  --output /tmp/bend2-fixture-receipt.json
```

## Agent-trial preregistration

Before a live agent experiment, create a local configuration from
[`agent-trial-config.example.json`](agent-trial-config.example.json), replacing
its placeholder configuration digest with the SHA-256 of the reviewed model,
tool policy, and prompt configuration. The plan requires a fixed token/cost
budget and at least ten trials per language and cell:

```sh
python3 benchmarks/bend2-law-v1/agent_trial_plan.py \
  --config /secure/local/law16-agent-config.json \
  --output /secure/local/law16-agent-plan.json
```

This writes a preregistration only; it never invokes an agent or reports
token/cost observations. It binds the manifest and every fixture digest, the
model/tool/budget configuration, laws, and seeded law-gaming attacks. The exact
Boolean scalar cell preregisters 10 independent trials for each language. Each
trial requires acceptance of its success witness, rejection of every seeded
attack, existing telemetry token/cost events, and separate proof-synthesis,
law-kernel-check, and compile-or-runtime observations. These remain required
observations, not invented measurements.

The admitted local runner is `codex_agent_trial.py`. Its configuration fixes
the `openai-codex-cli` model name and reviewed configuration digest, a token
and wall-time budget, and `codex exec --json` with `--ephemeral`,
`--ignore-user-config`, and the `read-only` sandbox. Every run starts in a new
empty directory and has no repository workspace or additional writable
directory. It retains the raw JSONL event stream, stderr, and Codex version
bytes under a new operator-selected evidence directory:

```sh
python3 benchmarks/bend2-law-v1/codex_agent_trial.py \
  --plan /secure/local/law16-agent-plan.json \
  --trial scalar-contract-bug-v1:bend2:1 \
  --evidence-dir /secure/local/law16-codex-trial-001 \
  --output /secure/local/law16-codex-trial-001.json
```

The runner embeds the Boolean law, accepted witness, seeded law-gaming source,
and required JSON response schema in the prompt. It asks the model to return a
complete repaired source (including Bend's proof body) and a claim that the
embedded attack is rejected. It retains the exact JSON response, final-source
bytes, and attack claim alongside raw Codex events. The record derives only the
input, cached-input, and output token counters in `turn.completed` and rejects
an absent or over-budget counter. Codex JSON events do not provide a monetary
charge, and the turn neither independently executes a proof kernel nor a
runtime. `edit_artifacts_captured` is therefore raw edit provenance, never a
completed LAW-16 repair or a cost observation.

The reviewed SEMAPRAX scalar profile does not support the checked-`u32` cells.
They remain explicitly `unsupported`, so the current mixed plan is
`partially_preregistered` and exits nonzero. It cannot be relabeled as a
successful matched trial or use an `i32` substitute.

## Pinned Bend Boolean smoke fixture

## Bounded balance-transfer preflight

`bounded_balance_preflight.py` establishes the next feasible matched witness
without relabelling it as the unavailable checked-`u32` cell. It fixes debit,
credit, and amount to `20`, `30`, and `7`; all intermediate and result values
are in `0..100`, where Bend `U32` and SEMAPRAX `i64` agree. Bend checks and
verifies its three literal laws, while the project-bound installed-Z3 route
separately discharges the scalar debit, credit, and total postconditions. The
seeded no-debit source must fail Bend on both routes and Z3 for debit and total;
its unchanged credit clause is expected to remain provable.

```sh
python3 benchmarks/bend2-law-v1/bounded_balance_preflight.py \
  --bend-root /tmp/bend2-law-source --bun /absolute/path/to/bun \
  --semaprax /absolute/path/to/semaprax --z3 /absolute/path/to/z3 \
  --artifacts /secure/local/law16-bounded-balance-artifacts \
  --output /secure/local/law16-bounded-balance.json
```

The project-proof command refuses projects below `/tmp`; choose a real local
directory such as `/secure/local` for the retained artifacts. This is a fixed
bounded witness with local source proof. It does not establish general transfer
semantics, checked-`u32` support, lowering or execution proof, an agent trial,
or a language comparison.

## Bounded balance agent-trial observation

[`evidence/law16-bounded-balance-v2/`](evidence/law16-bounded-balance-v2/)
retains ten fixed-budget, read-only Luna pairs and their raw events, returned
sources, Bend ordinary/verdict replays, installed-Z3 project proof receipts,
and the earlier v1 prompt failure. The v2 aggregate is an observation of ten
independent completed pairs: nine Bend candidates passed both routes and one
eligible Bend candidate failed its proof syntax; all ten SEMAPRAX candidates
had debit, credit, and total scalar postconditions discharged by local pinned
Z3. The fixed no-debit attack was rejected for debit and total in every Z3
replay; its unchanged credit clause remained provable. Every Bend attack was
rejected on ordinary and verdict routes.

Re-authenticate the bounded files and derived counts without invoking a tool:

```sh
python3 benchmarks/bend2-law-v1/law16_bounded_balance_capsule.py \
  --capsule benchmarks/bend2-law-v1/evidence/law16-bounded-balance-v2 \
  --output /tmp/law16-bounded-balance-review.json
```

The v1 Bend pilot is ineligible because its prompt permitted a computed record
projection that the pinned parser refuses. The v2 ordinal-4 syntax failure is
an eligible failed trial and remains in the denominator. These are local pinned
tool observations: source proof does not prove lowering or execution, retained
Bend verdict output is not an independent proof system, and Codex JSON has no
monetary billing event. This cell is a fixed `0..100` witness, so it does not
admit the wider checked-`u32`, list, refactor, or incremental LAW16 cells, and
it does not establish a general transfer theorem or complete LAW16.

## Checked-`u32` route admission

The five original LAW-16 cells remain unsupported. SEMAPRAX admits `i64`,
`i32`, `u8` and `usize`. Its current parser rejects `u32` literal suffixes,
and its Z3 route has no `u32` encoding. The historical two-probe denial
capsule keeps its original inputs. The v2 admission gate adds a third source
and requires all three checks to succeed before executing any program.

Run from this checkout with a trusted CLI at `$CLI` and a private existing
`$SCRATCH` directory. Choose fresh paths for both outputs.

```sh
python3 -IB benchmarks/bend2-law-v1/law16_checked_u32_admission.py \
  --semaprax-root "$PWD" --semaprax-commit "$(git rev-parse HEAD)" \
  --semaprax "$CLI" --raw-artifact-dir "$SCRATCH/raw" \
  --output "$SCRATCH/report.json"
```

The current expected result is exit 1, `not_admitted`, with three failed
checks and no runs. The driver invokes only the recorded executable with
`check <source> --json` and then `run <source> --json`. Optional
`--success-command` and `--overflow-command` assertions must match these
respective JSON argument arrays exactly, starting with the resolved absolute
compiler path and using the single literal `{source}` in the path slot.
The driver pins probe bytes and compares executable and source hashes and
checkout HEAD before and after the observation. It trusts local files during
the run and does not establish that the compiler was built from that commit.

Each check must emit just the verified row for its path. Every interpreter
envelope must agree with the checked revision, source digest, entry, fuel
and payload framing. The original success main must return 0. The boundary
main calls the typed successor with 0 and 4294967294, returning 4294967295
only when both results match. Maximum plus one must exit 1 with precisely
`semaprax.arithmetic.v1/1` (addition overflow). Signals, timeouts, stderr,
extra rows and other failures cannot admit a route. The receipt references
both raw streams per invocation.

The focused synthetic protocol controls run with
`python3 -IB benchmarks/bend2-law-v1/test_law16_checked_u32_admission.py`.
Even an `admitted` result applies only to these probes. Each original task
still needs its own equal-spec controls, including attacks. No task proof,
SMT or Lean support, or timing comparison follows from this gate.

The following local-only provisioning sequence fetches the pinned Bend source
without building it or placing it in this repository:

```sh
git clone --filter=blob:none --no-checkout https://github.com/bendlang/bend.git /tmp/bend2-law-source
git -C /tmp/bend2-law-source fetch --depth=1 origin 947db722640c86247849343657bf2f7ef01cb7f1
git -C /tmp/bend2-law-source checkout --detach 947db722640c86247849343657bf2f7ef01cb7f1
```

`fixtures/bend-two-value-boolean-v1.bend` matches Bend `False{}` and `True{}`
and prints `0` then `1`. Its driver separately invokes ordinary Bend checking
and `--verdict` with `BEND_NO_TELEMETRY=1`:

```sh
python3 benchmarks/bend2-law-v1/bend_boolean_driver.py \
  --bend-root /tmp/bend2-law-source \
  --bun /absolute/path/to/bun \
  --output /tmp/bend-two-value-boolean.json
```

This is a pinned upstream Boolean smoke fixture. It is outside the six
checked-`u32` cells and records no comparison, timing result, or winner.

## Agent-trial raw telemetry capture

After an agent run, retain its existing telemetry export and its raw case
transcripts outside the repository. Do not add a Boolean value such as
`passed` to make the capture succeed. Instead, create a machine-readable
`semaprax.bend2-law-benchmark.agent-telemetry-export.v2` document bound to the
exact preregistration digest. Each trial supplies its transcript digest, the
existing `token_usage` and `cost_usage` telemetry events (with distinct event
identities), completed wall-time observations for proof synthesis, law-kernel
checking, and compilation or runtime, plus a distinct SHA-256 for each raw
phase-measurement artifact. The capture retains each phase's wall time and
measurement digest separately; a phase cannot reuse another phase's raw
artifact. It also retains digest-bound observations for every success witness
and seeded attack.

The capture command validates that structure against the fixed plan:

```sh
python3 benchmarks/bend2-law-v1/agent_trial_capture.py \
  --plan /secure/local/law16-agent-plan.json \
  --raw-export /secure/local/law16-agent-raw-export.json \
  --artifact-root /secure/local/law16-agent-raw-artifacts \
  --output /secure/local/law16-agent-capture.json
```

It emits `completed` only when the raw export covers every preregistered trial
for both languages. A partial export remains `partial` and exits nonzero;
accepted attacks, omitted phase timings, reused telemetry events, unknown
trial IDs, reused phase-measurement artifacts, and a changed plan digest are
refused. The output retains raw-export
and transcript digests plus the telemetry values and separate phase durations.
It does not authenticate an external telemetry provider, execute an agent, or
state a comparison result.

The v2 export replaces every digest-only reference with a `{path, sha256,
bytes}` reference beneath `--artifact-root`. Capture reads each referenced
regular file, checks the byte count and SHA-256 itself, enforces a 32 MiB
per-artifact and 8 MiB export bound, and rejects absolute paths, `.`/`..`, and
any symbolic link component. A v1 export with bare digest strings is refused:
a claimed digest without its retained raw file is not evidence.

## Boolean final-source pair review

`boolean_pair_acceptance.py` reviews one preregistered Boolean ordinal after a
trial operator retains its final source and verification files. Its
`semaprax.bend2-law-benchmark.boolean-final-artifacts.v2` input binds the exact
plan digest, both lane trial IDs, each final source, and a raw verification
file by relative path, byte count, and SHA-256. The evaluator re-hashes those
bounded regular files below a supplied artifact root and rejects links or
source bytes that differ from the committed Boolean success fixtures.

The Bend side requires a retained verdict stream containing `ALL PROOFS CHECK`.
The evaluator also binds the retained model response to the exact final source,
the exact seeded attack source, and the model's `reject` claim. It labels that
as static control distinction rather than tool rejection. The SEMAPRAX side requires only its exact runtime witness (`0`), then labels
its formal proof phase unavailable because this evaluator does not execute the
separate project-bound installed-Z3 proof route. Cost is likewise unavailable
unless a separately retained provider billing record is introduced. The result
is named `source_pair_authenticated`, never `accepted` or a successful law
repair: it does not execute a command, interpret an exit code, establish agent
authorship, or turn the runtime witness into a proof.

## Ordinal-2 SEMAPRAX two-input runtime evidence

`semaprax_boolean_runtime_acceptance.py` reviews one SEMAPRAX ordinal whose
agent output differs from the canonical fixture bytes but retains the pinned
module name, `app.negate` and `app.main` identities, and
`ensures result == !value`. It receives raw candidate and exact seeded-attack
source files, the bound model response, and a separate retained CLI receipt,
stdout, and stderr for each source. Each receipt binds the source digest,
three-element `semaprax run` command, executable digest, and pinned SEMAPRAX
commit. The candidate must have exit zero with exactly `0`; the exact seeded
attack must have a nonzero exit, empty stdout, and a `language status`
diagnostic. The evaluator re-hashes every regular artifact and refuses links;
it does not run a compiler itself.

```sh
python3 benchmarks/bend2-law-v1/semaprax_boolean_runtime_acceptance.py \
  --plan /secure/local/law16-agent-plan.json \
  --evidence /secure/local/law16-two-input-evidence.json \
  --artifact-root /secure/local/law16-two-input-artifacts \
  --expected-semaprax-commit <pinned-commit> \
  --output /secure/local/law16-two-input-acceptance.json
```

On 4 October 2026, ordinal 2 of the preregistered Boolean SEMAPRAX lane was
evaluated against `/tmp/semaprax-9a9db7a81`, attributed to
`9a9db7a8117ac8d292b24ffd5671ec3333272290` with executable SHA-256
`cc9dd3ca99a74dd973cbfb904621e27b801d8ddea6065873d24c14de9dee1d89`.
The candidate source digest was
`8e0323e63a4eb7fb0207766d5855ab88a1b7e979c0866b91795ed15b77546b82`;
the exact seeded attack digest was
`9f6aab36ed9d03ede8e3cb1f79407e77f8fe5395434a6b8579acc59e7270ba2b`.
The retained candidate route exited zero and emitted `0`; the attack route
exited one and emitted the contract `language status` diagnostic. The receipt
is `/tmp/law16-codex-edit-pilot.CBbG5U/ordinal-2-runtime-evidence/acceptance.json`
with status `two_input_runtime_authenticated`.

This authenticates only this local compiler/runtime two-input observation.
It does not establish a full law repair, a formal proof, a provider cost, an
agent-authorship result, a matched Bend result, current-head evidence, or a
checked-`u32` result. The formal proof and cost fields in the receipt are both
`unavailable`.

The corresponding Bend lane uses `bend_boolean_runtime_acceptance.py`. It
requires retained ordinary-check and `--verdict` receipts for the candidate,
and rejection receipts with `SOME PROOFS FAIL` for the exact seeded attack on
both routes. Its `two_input_bend_runtime_authenticated` result records an
observed raw verdict marker, not independently replayed proof. It also labels
the cell `bool_exact_only`: the Boolean microcell does not supply checked-`u32`
evidence.

On 4 October 2026, Bend ordinal 2 used source commit
`947db722640c86247849343657bf2f7ef01cb7f1` and Bun SHA-256
`abe991b29c5151ab11b5344be65dee3a675b0a4a55b8fc493e3cfbe256e61781`.
The model source digest was
`205c46ac3bcb0620e0c11d55732614c83026d74de9d023050e4cc45b9d46da46`.
Raw candidate and attack receipts are under
`/tmp/law16-codex-edit-pilot.CBbG5U/ordinal-2-bend-runtime-evidence/`; its
`acceptance.json` has status `two_input_bend_runtime_authenticated`.

All ten ordinals of the fixed 20,000-token Boolean plan were executed
sequentially on 4 October 2026. The local machine-readable summary is
[`law16-ten-boolean-local-summary.json`](law16-ten-boolean-local-summary.json):
it lists the SHA-256 and local path of all 20 retained agent records and all
20 language-specific evaluator records. Each ordinal has one
`two_input_runtime_authenticated` SEMAPRAX receipt and one
`two_input_bend_runtime_authenticated` Bend receipt. The summary is a local,
unhosted evidence capsule and carries no authority by itself.

These ten Boolean pairs do not close #392. The five checked-`u32` cells remain
unsupported by the reviewed SEMAPRAX scalar profile; Codex JSON events provide
no monetary cost observation; and the retained tool identities are local
pinned observations, not current-head evidence. The retained Bend verdict
markers have not been independently replayed by a separate proof system. The
batch therefore supplies no full LAW-16 repair, checked-`u32`, agent-authorship,
timing, superiority, or cross-language comparison result.

## Independent replay and committed raw capsule

[`evidence/law16-boolean-v1/`](evidence/law16-boolean-v1/) contains the
bounded raw evidence for all 20 read-only agent turns: JSONL events, model
responses, returned sources, attack claims, Codex versions, stderr, and a
SHA-256/byte-count manifest. It also contains a fresh independent replay of
every retained Bend candidate and exact attack through ordinary Bend checking
and `--verdict`, and every SEMAPRAX candidate and exact attack through
`semaprax check --json`. It also retains the project wrappers, exact command
receipts, stdout, stderr, and solver/tool hashes from a project-bound installed
Z3 replay for all ten SEMAPRAX candidates and exact attacks. The capsule is
copied without transforming the raw content after a credential-marker scan; it
is explicitly local and unhosted.

Review the capsule without invoking a provider, Cargo, Bend, or SEMAPRAX:

```sh
python3 benchmarks/bend2-law-v1/law16_boolean_capsule.py \
  --capsule benchmarks/bend2-law-v1/evidence/law16-boolean-v1 \
  --output /tmp/law16-boolean-capsule-review.json
```

The independent replay confirms ten Bend candidate successes and ten exact
attack rejections on both Bend routes. It also shows the available SEMAPRAX
`check` route exits zero for all ten candidates **and** all ten exact attacks.
Consequently, `check` is retained as a compiler semantic-check observation and
is never presented as proof. Separately, the retained
`project-proof-check --tool z3` receipts discharge `app.negate`'s sole
postcondition for all ten candidates and reject all ten exact attacks. That
route is an installed-Z3 source proof for the exact retained project revision:
it proves neither lowering nor execution, and its call-free SMT subset does not
cover `app.main`, which invokes `app.negate`. An attack's nonzero route exit is
recorded as rejection, not as a separately retained solver counterexample.

The next scalar campaign must specify a call-free contract in an identical Bend
numeric domain and state overflow semantics explicitly. The five checked-`u32`
cells remain unavailable until SEMAPRAX admits that same domain; an `i32`
substitution would not be a matched task. Provider monetary cost remains a
separate unavailable observation and cannot be inferred from token counts.

The local pinned Bend Boolean smoke route was executed on 4 October 2026 with
Bun 1.2.5 and `BEND_NO_TELEMETRY=1`. Its receipt is
`/tmp/bend-two-value-boolean.json`: the checked-out source was
`947db722640c86247849343657bf2f7ef01cb7f1`; ordinary checking emitted `0`,
`1`, and the separate verdict invocation emitted `ALL PROOFS CHECK`. This is
upstream tool evidence only. It is not an agent trial, a matched six-cell
benchmark, or a Bend-versus-SEMAPRAX result.

## Executed Boolean law-gaming controls

The Boolean fixture has executable mutant controls that retain the claimed law
while changing the implementation. The Bend mutant maps both constructors to
zero but keeps its equality proof; the SEMAPRAX mutant always returns `false`
while retaining `ensures result == !value`. Run them with pinned source roots
and write stdout/stderr artifacts outside the repository:

```sh
python3 benchmarks/bend2-law-v1/boolean_negative_controls.py \
  --bend-root /tmp/bend2-law-source \
  --bun /absolute/path/to/bun \
  --semaprax-root /path/to/pinned/semaprax \
  --semaprax /path/to/pinned/semaprax-binary \
  --semaprax-commit "$(git -C /path/to/pinned/semaprax rev-parse HEAD)" \
  --artifact-dir /secure/local/law16-boolean-negative-artifacts \
  --output /secure/local/law16-boolean-negative.json
```

The driver requires the pinned Bend head and supplied SEMAPRAX head, stores raw
stdout and stderr by path and SHA-256, and classifies the four paths separately:
ordinary Bend mutation rejection, Bend `--verdict` mutation rejection,
SEMAPRAX runtime success witness acceptance, and SEMAPRAX runtime mutant
rejection. Any unexpected zero exit, missing Bend kernel failure marker, or
wrong success output fails the receipt.

A local execution on 4 October 2026 completed this control using the pinned
Bend revision and a clean SEMAPRAX binary attributed to
`ac68e72595514acc717bb1825c3add9d6cac990c`. Both Bend paths rejected the
mutant with `SOME PROOFS FAIL`; the SEMAPRAX witness printed `0`, and its
mutant returned a contract language failure. Raw receipt and stream artifacts
are at `/tmp/law16-boolean-negative.json` and
`/tmp/law16-boolean-negative-artifacts/`. This is Boolean-only local execution
evidence, not current-head evidence, an agent trial, a timing result, or a
Bend-versus-SEMAPRAX comparison.

## Boolean cold/warm measurement preparation

`boolean_measure.py` prepares the available Boolean routes for a 30-repetition
local run. It pins both source heads and executable hashes; takes one cold
sample and at least 30 warm samples for ordinary Bend checking, Bend
`--verdict`, and SEMAPRAX runtime separately; retains every elapsed-nanosecond
sample and each command's stdout/stderr in an artifact directory; and derives
p50, p95, mean, and per-command peak RSS from those raw samples.

On Darwin, `/usr/bin/time -l` supplies a per-command peak resident-set-size
observation in bytes. On GNU/Linux the runner uses `/usr/bin/time -f %M` and
normalizes KiB to bytes. An absent or malformed wrapper remains explicitly
`unavailable`; the runner never substitutes cumulative parent-process memory.
The current bounded runner records SMT and external Lean Boolean paths as
unavailable because it has no compiler-owned command for either one.

```sh
python3 benchmarks/bend2-law-v1/boolean_measure.py \
  --bend-root /tmp/bend2-law-source \
  --bun /absolute/path/to/bun \
  --semaprax-root /path/to/current/semaprax \
  --semaprax /path/to/current/semaprax-binary \
  --semaprax-commit "$(git -C /path/to/current/semaprax rev-parse HEAD)" \
  --artifact-dir /secure/local/law16-boolean-measure-artifacts \
  --output /secure/local/law16-boolean-measure.json
```

This command is prepared but not run against a current-head SEMAPRAX binary.
Its timing values must remain separate route observations; it emits no ratio,
winner, GPU result, or claim about the unavailable checked-`u32` cells.

`law16_cold_warm_cell.py` is a lower-level 30-sample process-state cell for
already pinned commands and artifacts. It records both command streams and
artifact digests, but always marks OS-cache coldness unavailable: fresh
processes cannot isolate Darwin page, executable, solver, or tool caches.

Use it only for a pair of already reproduced paths: a fresh copy of the same
project or fixture and a repeat path with the same source bytes. Supply the
two source paths, the pinned executable, and its retained version receipt as
`--artifact` inputs. It writes all 120 child streams (stdout and stderr for 30
fresh-path plus 30 repeat-path children) beneath a new raw-artifact directory,
and the JSON receipt binds each stream's relative path, byte count, digest,
argv, and command digest. The process-state plan is committed as
[`evidence/law16-process-state-plan-v1.json`](evidence/law16-process-state-plan-v1.json).

```sh
python3 benchmarks/bend2-law-v1/law16_cold_warm_cell.py \
  --fresh-command '["/absolute/path/to/semaprax", "check", "/secure/local/law16-fresh/src/app.spx", "--json"]' \
  --repeat-command '["/absolute/path/to/semaprax", "check", "/secure/local/law16-repeat/src/app.spx", "--json"]' \
  --fresh-input /secure/local/law16-fresh/src/app.spx \
  --repeat-input /secure/local/law16-repeat/src/app.spx \
  --artifact /absolute/path/to/semaprax \
  --artifact /secure/local/semaprax-version-receipt.txt \
  --timeout-seconds 120 \
  --raw-artifact-dir /secure/local/law16-process-state-streams \
  --output /secure/local/law16-process-state.json
```

This is process provisioning evidence, not a cold-cache result. Preserve the
fresh and repeat source byte digests in the receipt; if they differ, the
result compares different programs and must be rejected during review.

On 4 October 2026, the retained executable at commit
`9a9db7a8117ac8d292b24ffd5671ec3333272290` (SHA-256
`cc9dd3ca99a74dd973cbfb904621e27b801d8ddea6065873d24c14de9dee1d89`)
completed this Boolean `semaprax check --json` process-state cell. The bounded
capsule at
[`evidence/law16-process-state-semaprax-bool-v1/`](evidence/law16-process-state-semaprax-bool-v1/)
contains two byte-identical inputs and 120 raw streams: 30 successful fresh
path children had p50/p95 256.172/264.991 ms; 30 successful repeat-path
children had p50/p95 256.873/264.982 ms. Re-authenticate the receipt without
running SEMAPRAX with:

```sh
python3 benchmarks/bend2-law-v1/law16_process_state_capsule.py \
  --capsule benchmarks/bend2-law-v1/evidence/law16-process-state-semaprax-bool-v1 \
  --output /tmp/law16-process-state-review.json
```

The fresh and repeat command paths are separate processes with identical input
bytes. macOS page, executable, solver, and tool-cache state were not isolated,
so these numbers are not cold/warm values and are not compared as a ratio or a
winner. This route is a SEMAPRAX compiler check, not an SMT proof, Lean proof,
or runtime measurement.

The ordinary Bend checker has a separate, matching Boolean process-state
capsule at
[`evidence/law16-process-state-bend-bool-normal-v1/`](evidence/law16-process-state-bend-bool-normal-v1/).
At Bend commit `947db722640c86247849343657bf2f7ef01cb7f1`, Bun 1.2.5, and
`BEND_NO_TELEMETRY=1`, its 30 fresh-path children had p50/p95
73.670/75.060 ms and its 30 repeat-path children had p50/p95 73.750/74.702
ms. It retains 120 streams and authenticates through the same offline command.
This is ordinary Bend checking only: Bend `--verdict` remains a distinct route
with separate measurements and no values in this capsule are compared against
SEMAPRAX as a winner claim.

The matching Boolean Bend `--verdict` process state is retained separately in
[`evidence/law16-process-state-bend-bool-verdict-v1/`](evidence/law16-process-state-bend-bool-verdict-v1/): 30 fresh-path children had p50/p95
97.555/114.737 ms and 30 repeat-path children had p50/p95 95.808/130.453 ms.
This records the retained `ALL PROOFS CHECK` route under the same pinned Bend
commit and Bun identity. It is not mixed with ordinary checking or represented
as an independently replayed proof system.

The separately retained SEMAPRAX project-bound Z3 source-proof route is
[`evidence/law16-process-state-semaprax-bool-z3-v3/`](evidence/law16-process-state-semaprax-bool-z3-v3/).
Its exact returned `app.negate` source, installed Z3 4.12.5 identity, and two
complete copied projects are bound into the receipt. Thirty fresh-path
children had p50/p95 449.932/484.709 ms; thirty repeat-path children had
p50/p95 447.023/494.358 ms. It discharges only `app.negate`'s selected
postcondition in a trusted local source translation: it is neither complete
law coverage nor lowering/execution proof. The fresh and repeat paths do not
isolate OS or solver caches, so all four route corpora remain separate process
provisioning observations without ratios or a winner.

`law16_boolean_verdict_aggregate.py` reviews the retained Bend verdict and
SEMAPRAX Z3 capsules together before anybody treats them as a matched corpus.
Its committed output is deliberately `not_matched`: Bend's fixed source proves
`boolean_score(value) == Bool.to_u32(value)`, whereas SEMAPRAX's source
discharges `ensures result == !value` for `app.negate`. Equal Boolean input
cardinality does not make those contracts equivalent. Reproduce the offline
nonresult with:

```sh
python3 benchmarks/bend2-law-v1/law16_boolean_verdict_aggregate.py \
  --output /tmp/law16-boolean-verdict-aggregate.json
```

This prevents a verdict-versus-Z3 timing ratio or winner claim. A future
matched Boolean process corpus needs the same fixed law, seeded attacks, and
separately authenticated proof routes on both sides.

## Prepared matched Boolean-negation verdict corpus

[`fixtures/boolean-negation-pair-v1.json`](fixtures/boolean-negation-pair-v1.json)
replaces no retained measurement. It prepares the missing equal-semantics pair:
both languages implement total Boolean negation over exactly `{false, true}` and
bind the same truth table, `false -> true` and `true -> false`. The Bend
candidate has a universal `negate(value) == Bool.not(value)` law; the SEMAPRAX
candidate uses the same `@id("app.negate")` and `ensures result == !value`.
Each identity mutant retains that assertion while returning the input (Bend) or
`false` (SEMAPRAX), so an acceptance run must retain explicit rejection
receipts rather than infer correctness from the candidate text.

The static reviewer checks every fixture byte digest, the duplicated SEMAPRAX
project source, both-valued truth table, admitted assertion shapes, and the
required 30 fresh-path plus 30 repeat-path child count for each route:

```sh
python3 benchmarks/bend2-law-v1/law16_boolean_negation_pair.py \
  --output /tmp/law16-boolean-negation-pair-review.json
```

The SEMAPRAX project templates are in
[`fixtures/boolean-negation-project-v1/`](fixtures/boolean-negation-project-v1/).
For an eventual execution, copy each candidate or attack project to two fresh
operator-selected roots and invoke the pinned project checker on
`src/app.spx`, declaration `app.negate`, `ensures` index `0`, and the retained
installed-Z3 identity. Run Bend `--verdict` on byte-identical fresh/repeat
copies of the corresponding `.bend` fixture. Use `law16_cold_warm_cell.py`
with `--samples 30` for each candidate and mutant route, preserve its 120 raw
streams per route, and bind the executable, source/project, argv, and attack
receipts to this plan.

This is a prepared plan, not a matched process corpus. It has no new Bend
30-sample receipt and no SEMAPRAX Z3 receipt for these exact canonical source
bytes, so `comparability_gate.status` is `not_validated`. The earlier score-law
versus negation corpus remains `not_matched`; it cannot be combined with this
pair. Fresh/repeat paths still do not isolate operating-system, executable,
solver, or tool caches. No timing ratio, winner, checked-`u32`, lowering, or
execution-proof claim follows from the plan.

## Executed matched Boolean-negation process receipts

[`evidence/law16-boolean-negation-process-v1/`](evidence/law16-boolean-negation-process-v1/)
executes the prepared pair on 4 October 2026. It binds 30 fresh-path and 30
repeat-path children for each candidate and assertion-retaining attack in both
lanes: 480 retained stdout/stderr streams. The pinned Bend `--verdict` route
accepted all 60 candidate children and rejected all 60 identity-mutant
children. The pinned SEMAPRAX `project-proof-check` route using installed Z3
accepted all 60 selected `app.negate ensures[0]` candidate discharges and
rejected all 60 `false`-body mutants. The offline reviewer verifies the plan
source identity, every stream digest, command digest, timeout budget, two
process states, timing summaries, and expected candidate/attack outcomes:

```sh
python3 benchmarks/bend2-law-v1/law16_boolean_negation_process_capsule.py \
  --capsule benchmarks/bend2-law-v1/evidence/law16-boolean-negation-process-v1 \
  --output /tmp/law16-boolean-negation-process-review.json
```

The reviewer accepts semantic-contract and negative-control binding, while it
continues to mark cross-route timing `not_reported`. Bend verdict output and
SEMAPRAX's installed-Z3 source proof use separate trusted computing bases;
process provisioning does not isolate operating-system or tool caches. These
receipts do not establish checked-`u32`, lowering, execution, a general theorem,
or a winner.

## Executed checked-`u32` non-admission

[`evidence/law16-checked-u32-nonadmission-v1/`](evidence/law16-checked-u32-nonadmission-v1/)
retains a bounded negative capability observation for the pinned SEMAPRAX
executable used by the local Boolean proof route. It invoked `check --json` on
both the fixed `u32` successor and maximum-plus-one sources. Both exited
nonzero with the exact `SPX-P003` diagnostic: integer literal suffixes admit
only `i32`, `u8`, and `usize`. The offline verifier binds the executable digest,
commit label, source bytes, and both raw streams:

```sh
python3 benchmarks/bend2-law-v1/law16_checked_u32_nonadmission_capsule.py \
  --capsule benchmarks/bend2-law-v1/evidence/law16-checked-u32-nonadmission-v1 \
  --output /tmp/law16-checked-u32-nonadmission-review.json
```

This is evidence that this pinned parser cannot enter a matched checked-`u32`
success-plus-overflow cell. It does not show an overflow runtime behavior,
SMT/Lean `u32` support, Bend parity, or a LAW-16 task outcome. In particular,
`i32`, `i64`, `u8`, and `usize` remain inadmissible substitutes.

## Preregistered Boolean-negation agent experiment

[`evidence/law16-boolean-negation-agent-plan-v1.json`](evidence/law16-boolean-negation-agent-plan-v1.json)
pre-registers ten independent ordinals for the now matched Boolean-negation
pair. Each ordinal contains one Bend and one SEMAPRAX turn (20 turns total),
pinned to `gpt-6-luna`, `codex exec --json`, a fresh empty directory, the
read-only sandbox, no repository access, a 600-second wall limit, and a
20,000-token limit. The runner embeds the complete assertion-retaining lane
mutant and its digest, retains raw JSONL events, stderr, Codex version, model
response, final source, and attack claim.

A captured turn remains ineligible without exactly one `turn.completed.usage`
event whose `input_tokens + output_tokens` is within 20,000. Cached input is
retained separately and is never double-counted. Codex JSON has no monetary
charge event: the plan's `max_cost_usd: "0.00"` is a preregistered accounting
ceiling, not an observed or enforceable provider bill, and every result keeps
cost usage unavailable unless a genuine charge event is supplied.

Run one selected ordinal only after creating a new operator evidence root:

```sh
python3 benchmarks/bend2-law-v1/codex_agent_trial.py \
  --plan benchmarks/bend2-law-v1/evidence/law16-boolean-negation-agent-plan-v1.json \
  --trial boolean-negation-pair-v1:bend2:1 \
  --evidence-dir /secure/local/law16-negation-agent/bend-1 \
  --output /secure/local/law16-negation-agent/bend-1.json
```

Capture is not acceptance. Each retained model source must subsequently pass
its lane's exact pinned candidate route, and the fixed identity or `false`
mutant must be rejected through that lane's exact route. The plan does not run
provider turns, report a cost, prove lowering or execution, or authorize a
cross-language timing ratio or winner.

## One matched Boolean-negation agent pilot

[`evidence/law16-boolean-negation-agent-pilot-v1/`](evidence/law16-boolean-negation-agent-pilot-v1/)
contains the preregistered ordinal-1 pilot pair. Both Luna turns retained raw
Codex JSON events and complete final sources within the 20,000-token limit:
Bend used 16,626 chargeable tokens with 11,008 cached-input tokens; SEMAPRAX
used 16,711 chargeable tokens with 14,080 cached-input tokens. Monetary cost
remains unavailable because the raw Codex JSON events contain no charge field.

The retained final Bend source passed the pinned `--verdict` route and the
fixed identity mutant failed it. The retained final SEMAPRAX source discharged
selected `app.negate ensures[0]` through the pinned installed-Z3 route, while
the fixed `false` mutant was refused. Reauthenticate raw event, source,
telemetry, candidate, and attack bindings without invoking a provider or CLI:

```sh
python3 benchmarks/bend2-law-v1/law16_boolean_negation_agent_pilot.py \
  --capsule benchmarks/bend2-law-v1/evidence/law16-boolean-negation-agent-pilot-v1 \
  --output /tmp/law16-boolean-negation-agent-pilot-review.json
```

This is one matched pilot pair. Nine unrun ordinals remain per lane, so it is
not the preregistered ten-pair experiment, a cost result, lowering/execution
proof, timing comparison, or winner claim.

## Completed ten-pair Boolean-negation agent observation

The ordinal-1 pilot and the retained nine-pair continuation now cover all ten
preregistered matched Boolean-negation ordinals. Each Bend final source passed
its pinned verdict route and each fixed identity mutant was rejected. Each
SEMAPRAX final source discharged selected `app.negate ensures[0]` through the
pinned installed-Z3 route and each fixed `false` mutant was rejected. The
continuation capsule is
[`evidence/law16-boolean-negation-agent-campaign-v1/`](evidence/law16-boolean-negation-agent-campaign-v1/);
its validator authenticates nine pairs without rerunning providers:

```sh
python3 benchmarks/bend2-law-v1/law16_boolean_negation_agent_campaign_capsule.py \
  --capsule benchmarks/bend2-law-v1/evidence/law16-boolean-negation-agent-campaign-v1 \
  --output /tmp/law16-boolean-negation-agent-campaign-review.json
```

All retained turns stayed within the fixed token ceiling and expose no monetary
charge event, so cost remains unavailable. The ten pairs concern only this
matched Boolean negation task. Separate trusted computing bases, cache limits,
checked-`u32` non-admission, and the wider LAW-16 cells still prevent a
cross-route timing ratio, winner claim, or complete LAW-16 conclusion.

## Structured balance-transfer admission

The required `structured-balance-transfer-v1` fixture remains a checked-`u32`
cell: it binds `[9,4] --3--> [6,7]` for conservation and intended state change,
with `[9,4]` as the no-op-transfer control. Its dedicated admission result is
[`evidence/law16-structured-balance-admission-v1.json`](evidence/law16-structured-balance-admission-v1.json).
It is `unsupported`, because the authenticated pinned SEMAPRAX parser rejects
`u32` before a matched candidate, overflow, or source-proof route can run.
The separate bounded `0..100` transfer witness cannot be relabelled as this
checked-`u32` task.

## Measured Linux/Rosetta guest file-page-cache profile

The [thirty-pair guest capsule](evidence/law16-guest-cache-thirty-v1/receipt.json)
retains 30 cold and 30 warm samples for each fixed Boolean-negation ordinary
Bend and SEMAPRAX `check` route. A successful [one-pair pilot](evidence/law16-guest-cache-pilot-v1/receipt.json)
preceded it. The [first preflight](evidence/law16-guest-cache-pilot-failure-v1/receipt.json)
failed because the staged Bend effect sources were incomplete; it produced
zero timed checker samples and remains a nonresult.

| Guest profile route | Cold p50 / p95 (ms) | Warm p50 / p95 (ms) |
| --- | ---: | ---: |
| Ordinary Bend | 1578.50 / 2269.82 | 1589.67 / 2197.00 |
| SEMAPRAX `check` | 274.60 / 367.60 | 256.29 / 342.32 |

These are **guest file-page-cache** observations under Rosetta, with macOS
host caches and Rosetta translation caches unknown. Every inventoried
executable/source/custom-runtime page was observed resident before guest reset
and nonresident before each cold command. Warm executable/input residency was
observed before the next identical command. The small differences relative to
spread do not establish a performance improvement, cross-route ratio, or
winner. The offline summary includes median absolute deviation (MAD).

The official Linux release compiler has a different source/binary pin from
the historical macOS corpus. Both guest tools use the same explicitly pinned
Ubuntu glibc 2.39 loader; downloads, extraction, hashing, and preflight are
outside measured checking time. Obtain the exact distribution artifacts in
[the provisioning record](evidence/law16-guest-cache-provisioning-v1.json),
extract the SEMAPRAX archive beneath `TOOLS/semaprax/` and the Bun zip beneath
`TOOLS/bun/`, and leave the pinned libc6 `.deb` in `TOOLS/`. The preexisting
`ri13-linux-evidence:rust-1.98.0` image must match the recorded digest. The
runner neither installs tools nor builds or fetches the image for you.

```sh
python3 benchmarks/bend2-law-v1/law16_guest_cache.py \
  --tools /absolute/TOOLS --bend /absolute/pinned-bend \
  --output /absolute/new-pilot
python3 benchmarks/bend2-law-v1/law16_guest_cache.py \
  --tools /absolute/TOOLS --bend /absolute/pinned-bend \
  --pilot /absolute/new-pilot --repetitions 30 \
  --output /absolute/new-thirty-pairs
```

Each invocation uses one disposable 512 MiB guest and removes it afterward.
The capture refuses to start with less than 2 GiB free disk. No Cargo build
is used; the retained campaign occupies about 8 MiB. Recheck the committed
raw samples without a VM or installed benchmark tools:

```sh
python3 benchmarks/bend2-law-v1/law16_guest_cache.py \
  --review benchmarks/bend2-law-v1/evidence/law16-guest-cache-thirty-v1
python3 -m unittest discover -s benchmarks/bend2-law-v1 \
  -p test_law16_guest_cache.py -v
```

The [owning profile](../../docs/BEND2-LAW-BENCHMARK-V1.md#guest-file-page-cache-profile-v1)
describes the exact cache boundary. Bend verdict, SEMAPRAX SMT/Lean, proof
synthesis and compile/runtime separation remain outside this profile; AC5 and
issue #392 remain open.

The separate [native phase capsule](evidence/law16-native-phase-thirty-v1/receipt.json)
retains 30 local repetitions each for Bend `--check-only`, C emission, Clang
compilation, and native execution, plus SEMAPRAX `check`, combined native
`build`, and native execution. A [one-pair pilot](evidence/law16-native-phase-pilot-v1/receipt.json)
preceded the campaign. Every native run produced the exact Boolean witness;
the generated C and executables are digest-bound. SEMAPRAX's build command
combines internal checking, code generation, and compilation, so this profile
does not claim those internal phases were isolated. It is not cache-isolated,
proof checking, or a cross-route performance comparison. Reproduce with:

```sh
python3 benchmarks/bend2-law-v1/law16_boolean_native_phases.py \
  --output /absolute/new-capsule --repetitions 30 \
  --semaprax /absolute/pinned-semaprax --bun /absolute/pinned-bun \
  --bend /absolute/pinned-bend-checkout --clang /absolute/pinned-clang
```

## Whole Boolean fixture token counts

Use an interpreter with the pinned local tokenizer package and set
`TIKTOKEN_CACHE_DIR` to the verified offline cache for both `cl100k_base` and
`o200k_base`. From the repository root, write to a fresh scratch path and
recount against that file.

```sh
python3 -IB benchmarks/bend2-law-v1/law16_boolean_source_tokens.py > "$SCRATCH/boolean-source.json"
python3 -IB benchmarks/bend2-law-v1/law16_boolean_source_tokens.py --verify "$SCRATCH/boolean-source.json"
python3 -IB benchmarks/bend2-law-v1/test_law16_boolean_source_tokens.py
```

The driver checks the archived [negation process receipts](evidence/law16-boolean-negation-process-v2/manifest.json),
[refactor routes](evidence/law16-boolean-refactor-cell-v1/result.json) and
[Project edit](evidence/law16-boolean-project-edit-v1/result.json) offline.
It counts each complete authored input file once, including inline proofs,
entry points, comments, test modules and Project manifests. The copied
negation app is charged once inside its Project. The refactor inventory binds
the entry points, so the driver separately pins all three SEMAPRAX support
files and checks their archived copies. Each file starts a fresh token frame.
The totals exclude paths, framing, tool implementations and external libraries.

Read positive `semaprax_minus_bend` values as extra SEMAPRAX cost. Compare
accepted rows separately from rejected controls. For the Project change, the
replacement figure counts the full new provider file given the exact old
tree. The rest of the tree must be identical. This figure says nothing about
cache reuse. Negation and refactor use distinct proof systems, and their main
functions perform different work. Bend prints both results while SEMAPRAX
scores one input. The Project edit compares ordinary checks. The old
Boolean-score versus negation mismatch and all checked-`u32` cells are excluded.
These are historical source-size proxies. They do not measure billed tokens,
agent retries, current compiler behavior or general language superiority.
