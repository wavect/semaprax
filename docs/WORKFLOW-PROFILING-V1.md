# Workflow Profiling v1

Status: **experimental, opt-in benchmark instrumentation**.

Audience: compiler contributors and performance operators.

Workflow profiling times selected compiler, Project, and prepared-interpreter
stages within bounds. It helps local performance investigations; it is neither
a language feature, semantic profile, nor authorization mechanism.

## Enabling the observer

The `unstable-workflow-profiling` Cargo feature is deliberately absent from the
default feature set. A normal build therefore contains no active workflow
observer and no profiling overhead at the instrumentation sites. The
`workflow_observer` benchmark also declares this feature as a required feature;
it must be enabled explicitly when building or running that target.

The feature exposes `semaprax::workflow_profile::capture`, `Observation`, and
the closed `Stage` inventory to the benchmark host. Instrumentation is compiled
at the selected sites only when the feature is enabled. The current stage
inventory is:

`parse`, `canonicalize`, `resolve`, `hir_validate`, `workspace_preflight`,
`project_link`, `graph_render`, `analysis_index`, `target_admission`,
`image_derivation`, `interpreter_preparation`, and `prepared_execution`.

Changing that inventory is a schema change for
`benchmark.workflow-observation.v1`; consumers fail closed on stage drift.

## Observation semantics

`capture` measures one synchronous operation with `std::time::Instant` and
stores its session in thread-local state. `Observation.total_ns` is elapsed wall
time for the whole closure. Each stage reports its call count, inclusive wall
time, and self wall time. Inclusive time includes nested instrumented stages;
self time subtracts nested instrumented time on the same thread. The sum of
self times is therefore useful for the closed instrumentation sites, but it is
not exhaustive CPU attribution.

The observer follows the thread on which `capture` runs. Work performed by a
worker thread is not traced as a separate interior: when the caller waits for a
worker, that wait is part of the caller's enclosing span. A capture started on a
child thread has an independent thread-local session and does not appear in the
parent's observation. Scheduling, blocking, preemption, and other host effects
remain in the wall-clock values.

Captures cannot be nested. A nested call returns `CaptureBusy` without running
its closure. The session is cleaned up on unwinding, so a panic does not leave
observation state active for later work. These refusal and unwind paths are
observability behavior; they do not turn a failed operation into a successful
measurement.

## Bounds and completeness

The enabled observer accepts at most 64 simultaneously open span frames and
1,000,000 span entries per capture. When either bound is reached, the live
operation continues, but additional spans are omitted and the observation is
marked `complete: false`. A malformed span drop also marks the observation
incomplete. The benchmark host asserts completeness and the campaign validator
rejects any incomplete sample, so truncated data cannot be summarized as a
normal observation.

The limits are an evidence bound, not a limit on compiler or interpreter
behavior. `complete: true` means that the bounded observer recorded all spans
that were opened at its instrumented sites for that capture and closed its
stack consistently. It does not mean that all work, all threads, or all CPU
activity was measured.

## Product equality and authority boundary

Timing is collected around ordinary operations and does not define their
results. The workflow observer compares the products of cold and warm frontend
arms, and compares traced and untraced execution outcomes; it also retains a
plain uncaptured timing for comparison. Those equality checks are the benchmark
fixture's guards against changing the product while observing it. They are not
proof that two arbitrary implementations are equivalent.

Observations carry no compiler, validation, execution, filesystem, workspace,
commit, or publication authority. They do not enter canonical source,
canonical formatting, semantic graph JSON, Wasm bytes, diagnostics, project
revisions, execution traces, or other generated artifacts. Recording or
serializing an observation cannot admit a target, authorize a transaction,
change an `ACTIVE` generation, or promote evidence. The observer is a benchmark
host facility and must not be used as a substitute for the ordinary locks,
checks, or commit boundaries.

## Campaign protocol and non-claims

`benchmarks/performance-v1/observe-workflows.py` launches the already-built
observer independently for each campaign, records the observer binary digest,
source inventory digest, commit, dirty-tree state, profile, host facts, and
configuration, and fails closed on source or binary drift. It requires a quiet
host before and after each campaign, bounds campaigns to 1–5 and samples to
1–20, rejects malformed or incomplete documents, and emits
`benchmark.workflow-campaign.v1`. A campaign is `quiet_observed` only after all
requested campaigns pass these checks; `nonquiet`, `failed`, and `drifted`
results are diagnostic evidence and are not successful measurements.

An observation or campaign does not claim:

- a hosted, cross-platform, physical-device, or production result;
- a speedup, regression, capacity limit, or ranking for real deployments;
- stable absolute performance across hosts, kernels, toolchains, profiles, or
  builds;
- exhaustive CPU, wall-clock, allocation, I/O, or worker-thread attribution;
- that an instrumented timing equals the performance of an uninstrumented
  release build; or
- that a quiet host removes all scheduler, thermal, cache, or background-work
  variance.

Use the values to compare like-for-like observations with the recorded subject,
fixture, profile, and host metadata. Product equality is a separate invariant
from timing equality, and neither one upgrades local benchmark evidence into a
semantic, hosted, or production claim.

## Native edit-to-build measurement

Status: the instrumentation and the command exist, and one repeated
verification is removed (see [One source verification](#one-source-verification)).
In a local two-sample edit run on Apple M3 Pro with Apple Clang 21.0.0,
the instrumented development compiler took 121 ms for print and 126 ms for
call. Compiling its emitted C alone took 120 and 126 ms, versus 59 and 52 ms
for the matching hand-written C. Each arm ran independently. These medians
do not establish a speedup from reusing verification.

`scripts/measure_native_edit_build.py` times small single-file native builds
beside matched C builds. It takes ordinary binaries, which give the latency a
user sees, and profiled binaries, which give the phases. Keep the profiled
builds in their own target directories:

```sh
cargo build --locked -p semaprax
cargo build --locked -p semaprax --release
CARGO_TARGET_DIR=target/profiled cargo build --locked -p semaprax --features unstable-workflow-profiling
CARGO_TARGET_DIR=target/profiled cargo build --locked -p semaprax --release --features unstable-workflow-profiling
python3 scripts/measure_native_edit_build.py --samples 5 --scratch /absolute/existing/scratch \
  --compiler dev=target/debug/semaprax \
  --compiler release=target/release/semaprax \
  --profiled dev=target/profiled/debug/semaprax \
  --profiled release=target/profiled/release/semaprax
```

It prints one `benchmark.native-edit-build.v1` document with every sample, the
median, minimum and maximum. Each of two fixtures has three workloads: `first`
(one sample), `edit` (a new one-line edit for each sample) and `unchanged` (the
same file again, to a fresh output). Every artifact runs once and must print the
text of its own edit, so a stale artifact ends the measurement. So do a compiler
that changes, unequal C from the profiled compilers, a different selected C toolchain, source drift, and an incomplete report. Supply an existing absolute scratch directory on the intended filesystem.

| Arm | Meaning |
| --- | --- |
| `semaprax:LABEL` | whole process of an ordinary binary |
| `profiled:LABEL` | phases of a profiled binary; `outside_phases` is process start and exit |
| `emitted_c`, `plain_c` | the recorded clang command on the emitted C and on hand-written C |
| `emitted_c_split`, `plain_c_split` | the same flags as a separate compile and link |
| `tool_startup` | `clang --version` |

To measure [development builds](#development-builds) too, add
`--dev-compiler LABEL=PATH` and `--dev-profiled LABEL=PATH`. They take the same
binaries and build with `--dev`. Their arms are `semaprax-dev:LABEL`,
`profiled-dev:LABEL`, `emitted_c_dev`, `plain_c_dev` and the two `_dev_split`
arms; the C arms need `--dev-profiled`. `build_options` in the document gives
the CLI options of each compiler arm. The measurement ends if the recorded clang
level is not `-O2` for an ordinary build or `-O0` for a development build.

`first_run` is the first execution of an artifact and is never part of a build.
`costs` ranks the phases and the excess of `emitted_c` over `plain_c`. That
excess, not the whole clang process, is what other C could avoid.

A profiled binary observes a build only when `SEMAPRAX_NATIVE_BUILD_PROFILE`
names an existing empty directory. A successful build then writes `emitted.c`
and `phases.json` (`semaprax.native-build-phases.v1`) there as new files; a
refused build writes nothing. An ordinary binary contains neither the variable
nor the sites. The phases are `frontend`, `verification`, `reservation`,
`c_emission`, `scratch`, `tool_process`, `publication`, `finish` and `observer`.
They partition the observed time and are separate from the `Stage` inventory.

Limits:

- `first` is the first build of the campaign for that fixture. The command does
  not clear the file cache, so it is not a cold-disk or cold-boot result. With
  several compilers, only the first `--compiler` runs before the others.
- Production runs clang once, so compile and link are known only from the split
  arms, which start the driver twice. Do not add them up as a production time.
- Plain C prints the same text but has no checked arithmetic or runtime.
- Only single-file `build --target native` is observed, not Projects.

Choose an optimization from the largest avoidable row in `edit`, in the release
binary as well as the development one. The development run points first to emitted C. The other costs
remain candidates for investigation.

1. `emitted_c_over_plain_c`: omit runtime C that the program cannot reach. The
   smallest printing programs do this now; see
   [Small printing programs](#small-printing-programs).
2. `within_c_emission.resolve`: emission still resolves names and validates the
   HIR. For a simple program this no longer includes a second source pass.
3. `scratch` and `publication`: the executable is linked in private scratch and
   then copied. A change must keep the fresh reservation and identity checks.

Artifact caching is not a candidate without a key that covers the source, the
compiler, the C toolchain and its SDK.

### One source verification

`build --target native` of a single file verifies the source before it reserves
the output. `verify::VerifiedSource` owns that program, can be made only by a
successful verification, and lends the program only immutably. C emission takes
it and resolves without a second source pass. It carries no HIR: resolution and
HIR validation still run after the reservation, so refusals keep their order.

The source is still verified again in these cases:

- a generic, effect-row, closure or Option lowering rewrote the program before
  verification;
- an owning closure is replaced by a direct call before emission;
- the build was refused and is tried again without what `main` does not reach;
- the program needs `--allow-read`, `--allow-write` or `--allow-env`; or
- another command is used: `run --native`, HTTPS, Web, callable or Project.

`verify::handoff` tests count the source passes and compare the C with that of
the ordinary emitters.

### Small printing programs

Status: implemented for single-file `build --target native`. A local five-sample run on an M3 Pro with macOS and Clang 21 produced mixed
results. Both compiler binaries were development builds with profiling support,
and both invoked the ordinary optimized native target. Times below are process
medians in milliseconds with phase collection off. The baseline uses the
compiler inputs from 016a750a8d. The revised build includes other compiler
changes in this batch, so the comparison cannot isolate pruning alone.

| Fixture | Edit before | Edit after | Unchanged before | Unchanged after |
| --- | ---: | ---: | ---: | ---: |
| Literal output | 129.1 | 120.7 | 123.4 | 125.0 |
| Function call | 129.3 | 133.4 | 127.0 | 133.0 |

The first baseline print took 2269.5 ms. First invocations are reported
separately by the runner and excluded from edit and unchanged medians.
These results do not demonstrate a consistent speedup.

The ordinary emitter validates and lowers the program first.
`codegen::native_small_command` then shortens that C for a program where:

- the only permit is `process.stdout.write`, which `println` implies;
- there are at most 16 functions and 256 expressions, with `i64` and `bool`
  parameters and results, and no contracts, generics or declared types; and
- bodies hold only literals, immutable `let`, binary operators, direct calls,
  string formatting and prints.

It makes two kinds of change:

- static runtime functions that no remaining code names are left out;
- the status recorder, the failure reporter and the text check are compiled
  once (`noinline`) instead of into each caller.

The C of the program's own functions is unchanged. Results, messages, exit
statuses and the refusal of bad arguments stay the same. If the runtime lacks an
expected statement, or the generated C contains preprocessing or assembler
spellings that can hide references, the build uses the ordinary C. The process
adapter retains its argument validation and current-directory handling.

Limits: `if`, loops, `let mut`, `print` of a string variable and every other
permit keep the full runtime. So do `run --native`, Projects, the public
`emit_c*` functions, and the part of a refused program that is tried again.
All ordinary system headers remain included.

### Development builds

[Five samples per repeated workload](../benchmarks/cross-language-v1/landscape/native-edit-dev-macos.json)
on an M3 Pro with Apple Clang 21 used the same profiling-enabled development
compiler for both options. Process wall times in milliseconds follow. Each
first invocation is a single observation with OS caches available. Edit and
unchanged times are medians, with collection of internal phases turned off.
Every invocation used a fresh destination and executed the resulting binary.

| Program | Option | First | Edit | Unchanged | Emitted C edit | Plain C edit |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Print | default | 125.3 | 123.1 | 126.0 | 114.3 | 57.9 |
| Print | `--dev` | 80.2 | 79.3 | 79.2 | 65.6 | 60.8 |
| Call | default | 136.2 | 132.5 | 138.7 | 131.3 | 58.9 |
| Call | `--dev` | 267.2 | 82.0 | 84.0 | 75.3 | 57.3 |

Median edit time fell by 36% and 38%. The first call build took longer.
Separate instrumented edits place the largest reduction in the tool process,
from 101.1 to 59.3 ms for print and 108.9 to 59.0 ms for call. The JSON
includes the frontend, verification, C emission, separate compile and link
runs, scratch, reservation, publication and binary hashes.

An [earlier two-sample control](../benchmarks/cross-language-v1/landscape/native-edit-baseline-macos.json)
used an optimized compiler without the new option. Its default edit medians
were 115.1 and 117.7 ms. The rows above compare the optimization levels of
the **generated program** within one compiler. They do not measure a change
to the execution speed of that program.

`--dev` changes two things: clang gets `-O0` instead of `-O2`, and the C of a
[small printing program](#small-printing-programs) is not shortened. Source
verification, the other clang flags, the private scratch, the fresh output
reservation and the identity checks before publication are the same. Nothing is
cached. `--json` reports the product as `native development executable`.

Limits:

- It needs one source file and the `native` target. Projects, other targets,
  `--profile`, `--managed-bytes`, `--function`, `--export` and `--certify` are
  refused with status 2 before any output exists.
- `run --native` and `test --target native` have no such option.
- The program runs slower and uses more stack for each call, so deep recursion
  can exhaust the stack earlier. Do not use it for run-time measurements.
- It adds no debug information.

## PLAN comparison diagnostic census

The same explicit feature also exposes `workflow_profile::plan_comparison`.
`Capture::begin(Binding)` enables a separate, current-thread, fixed-storage
census; `finish` must follow compiler owner teardown. It never enables an old
comparison arm, changes admission, or changes any payment, work request, result,
cap, diagnostic, or publication. The existing timing capture is independent.
This is **instrumented production-algorithm** data when the library is built
without `cfg(test)`, and **instrumented library-test** data otherwise. Neither
is default-shipping evidence or a wall-time/allocation performance result.
The fixed TLS storage and instrumentation frames are outside the compiler's
allocation ledger; this overhead is not a saving and is not priced as compiler
work. Recording does not allocate Rust heap storage. Formatting the report is a
host operation after teardown.

The closed route records actual reached prefixes: owner admission, successful
left/right prepare payments and completed resets, prepared pairs P, comparison
rounds N, pair-scope/match payments, STEP (including its EMPTY bank), LOAD,
exhausted segments, TAIL, segment heads and tail-Some yields, left/right
exhaustion, terminal comparisons, and invocation success/end/unwind. Per-site
byte totals include only successful admitted banks, never future iterations.
Each detailed row carries the actual compiled invoice, copied function span,
payer and selected-route classification. Refused prefixes remain distinct from
successful invocations; counters do not authenticate a budget or source.

Storage retains 128 detailed invocation rows plus checked aggregate counters.
Exceeding that bound marks `detail_complete: false` while aggregate counting
continues. Nesting beyond 32 also loses detail. Checked overflow, reentrant
storage access, or inconsistent guard closure invalidates `counts_complete`;
a live invocation refuses `finish`. Sessions and guards are thread-bound and
capture generations cannot wrap. Function IDs retain full byte length, SHA256,
and a bounded byte prefix, which can end within UTF-8 and is never a full-string
claim. No function/payer pointers survive teardown.

`Binding` is explicitly caller-labelled fixture/source metadata, with optional
caller revision bytes. It carries no validation authority. The two existing
native string-vector fixtures emit this diagnostic only with the feature,
after their original generator returns or unwinds; they retain all original
inputs, options, C fault/allocation assertions and panic payloads. Their label
marks revision unknown: the external round manifest must bind the actual source
HEAD and instrumented binary. No old shipping baseline, application admission,
or complete old/current net is established by a census alone.

The same `Capture` also returns an independent fixed `paid_phases` bank for
cleanup canonical rebuilding/frontier validation, structural replay, factored construction and
comparison, HIR/PLAN path construction, and final comparison. This bank never
uses comparator rows, serials, event counters, or their nesting stack. Each
phase has an explicit payer (`ActiveBuilder`, `Unobserved`, `Oracle`, `Selected`,
or `Unknown`) and lexical origin (`Shipping` or `TestCrosscheck`). Ordinary
test-only crosschecks can debit the active builder; their true payer is retained
while their children inherit `TestCrosscheck`. That label never exempts a check
or changes its account. Production-library captures contain no such test hook.

`CanonicalRebuild` deliberately encloses frontier current/finish/advance, full
plan rebuilding, and canonical comparison; it is not a narrower constructor-only
measurement. Phase scope exit is not semantic success. The bank records balanced entries and
ends, normal exits, unwind, ordinary sticky-refusal prefixes, unknown intervals,
and checked sums of known same-ledger debits. Values are inclusive: nested
phase totals must not be added. Restoring even the same outer ledger invalidates
an enclosing snapshot through the existing epoch; missing or foreign accounts
remain unknown rather than zero. Phase overflow or inconsistent closure is
reported separately from comparator counters; a live phase refuses `finish`.
No pointers survive teardown. Instrumentation and its fixed TLS bookkeeping
remain absent in a default build, and supply no allocator/RSS measurement,
forecast discount, application admission, fee credit, or validation authority.
The feature-only native Normalizer owner uses the exact six application and six
standard-library sources through public semantic-workspace initialization at
its unchanged default 64MiB cap. It reports an actual refusal without relabelling
that refusal as successful application qualification.

The #905 suffix selector appends `EmptySelectorAdmitted` and
`EmptySelectorSkipped` to the existing closed comparator-site sequence; earlier
site indices and meanings remain unchanged. The former records only an actually
admitted `size_of::<bool>()` bank, the latter the ensuing structural empty
branch with zero admitted bytes. The old `IdentityEmptyProbe` remains the
original full-PROBE empty-branch event for independently compiled old callers;
it is not reused for the cheaper selector. Nonempty shipping runs still report
their full retained `IdentityProbeAdmitted` bank. These additive counts retain
the same fixed capture, overflow, partial-prefix and source-binding rules and
supply no admission or whole-net conclusion by themselves.

The #907 diagnostic successor appends final independent-comparison admissions at
site indices52–55: `FinalFlatAdmitted`, `FinalSharedAdmitted`,
`FinalStepAdmitted`, and `FinalTailAdmitted`. All previous52 indices and meanings
remain unchanged. Counts and admitted bytes record successful actual banks,
including exhaustion visits; they do not relabel these as PLAN-sort packets.
The separate100-row paid-phase bank and its10×5×2 ordering remain unchanged.
Matched old/current arms must retain this same additive observer API and hooks.


### #899 scoped capture receipt

The successor selector `shared_identity_replay_opt_in_capture_reports_actual_k_banks_and_complete_teardown`
passed on arm64 macOS 26.5.1 using Rust 1.98.0
(`88d9e12ae178fab0fb5cc050a94da85685d449ea`). Its 16-observation shared
fixture ran through the actual comparator, active-builder account, independent
per-pair census and allocation observer. The original selector and a second run
that printed its results both passed every retained assertion. The single
invocation completed with seven prepared pairs, 119 rounds, seven identity
hits, 105 certified observations, 525 replayed work calls and zero captures.

| Admitted bank | Admissions | Cumulative bytes |
| --- | ---: | ---: |
| Identity probe | 7 | 336 |
| Identity detector | 7 | 119 |
| Identity replay | 0 | 0 |

The complete measured comparison reserved 74,338 builder bytes. Actual
allocator requests and frees were 529 bytes each, with 529 bytes peak and
zero bytes live at teardown. The fixture supplied its original
`MAX_REPLAY_WORK_UNITS`, `usize::MAX` builder limit and zero floor.
These numbers describe a test-scoped, instrumented synthetic invocation.
The shipping whole-32 caller and external application receivers have separate
qualification requirements.

The measured checkout contained a pending replay change subsequently committed
in `eb5db2f9cc884bffad1aa96ccbe39d536821f011`. That revision reproduced all
82 staged source files and eight intact inputs, including the original
`include_bytes!("shared_prefix_tests.rs")` binding. The file's SHA-256 was
`9bfd857d505472493dc846ca8f0e34f976a0251933348f3fee003d1b75b9a796`.
The historical `3522497d7db05f6531dd11fb2bcd209f36638fce` selector bound a
different file, SHA-256
`c06315604b876851db4bfadc733b6a7f6a11fd6e254170f11d95cc0c5399a6fe`,
and checked an earlier set of banks.

Use the replay script from this receipt with the measured source revision.
Supply a fresh scratch directory, the `OUT_DIR` containing the Cargo build's
generated `installed_diagnostic_codes.rs`, and the verbose log of its locked
default-feature library build. The driver reuses those Rust and native
dependencies, enables workflow profiling, and checks its source digest before
linking. Omit `--cargo-log` to verify the source stage alone.
[Scoped replay script](evidence/ordinary-plan-comparison-899/replay.py)

```sh
OUT_DIR="$build_output" python3 docs/evidence/ordinary-plan-comparison-899/replay.py \
  --repo "$measured_checkout" --scratch "$external_scratch" --cargo-log "$cargo_log"
```

## Path-family request census v1

The feature-only resolved-core report additionally carries three fixed rows per
attempt: residual, ordinary path-state replay, and selected path-state replay.
The additive diagnostic line schema is `semaprax.path-family-census.v1`.
Existing attempt ordinals, operation/stage labels, exclusive debit buckets and
first-refusal ownership remain unchanged. Family debit bytes independently
partition the same attempt's consumed bytes; family totals do not replace the
existing operation attribution. Selected scope includes its caller receiving
fees before body entry, which can therefore refuse with zero body entries.

Rows count actual entered/ended/error/refused/unwound scopes, full successful
terminal arities, Empty/One/Many incoming observations, admitted Box formations,
held transfers, equal duplicates, promotions and tree insertion requests.
Request counts and requested/admitted bytes describe real ledger requests;
they are **not physical allocator counts or B-tree node allocations**.
Known descendant ledgers without a separate attempt are recorded in the nearest
owning attempt with explicit descendant subsets. Raw descendant request bytes
must not be added to the parent's eventual settlement debit. Separate attempt
rows must not be summed as disjoint application work.

Tags bind only telemetry to the actual live ledger, capture generation and
checked ledger-install serial; no pointer survives teardown. Missing/stale
owners, unbalanced scopes, reentrant access or checked overflow make evidence
incomplete. Counter updates never choose a compiler result, acquire authority,
change invoices or limits, or allocate dynamic storage. The fixed observer
storage/layout report includes these rows. Formatting happens after teardown.
The six unchanged application inputs still require exact plain/observed product
equality and complete final-attempt receipts before any application attribution;
fixture allocator metrics alone supply no application-family allocation census.

## External feedback measurements

The [edit trace](../benchmarks/cross-language-v1/rattle/README.md#paired-edit-and-delivery-measurements)
measures from outside the instrumented process. It keeps setup, request
encoding, syntax errors, retained refresh, selected-law verdict, native
build and independently checked process output distinct. It exercises
overlapping requests and compares against separate fresh processes.
Recorded timing, sample distributions and candidate regression budgets
belong to the benchmark. They do not enter canonical evidence or a
pass/fail CI time limit.
