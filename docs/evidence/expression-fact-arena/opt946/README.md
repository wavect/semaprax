# Expression-fact arena reachability in authenticated Projects

Status: retained evidence; the recorded scope and qualification below apply.

Audience: compiler contributors, tool authors, and reviewers.

On December 11, 2026, the public Project loader reached the expression-fact arena from **two** cleanup replay paths. The lexical path matters to [#946](https://github.com/wavect/semaprax/issues/946) because it grows a separate node vector for each function measured here. An estimate based solely on reusable invocation backing misses those allocations.

| Checked-in Project | All node-vector allocations | All requested bytes | Peak live node-vector bytes | Lexical allocations | Lexical requested bytes |
|---|---:|---:|---:|---:|---:|
| calculator-project | 16 | 20,760 | 11,520 | 0 | 0 |
| catalog-scoped-record-successor | 100 | 330,480 | 46,080 | 15 | 45,840 |
| shiftsim-typed-record-successor | 136 | 510,360 | 99,840 | 64 | 237,000 |

The remaining allocations used invocation backing. Two Catalog functions and nine ShiftSim functions used lexical replay. `shiftsim.schedule.run` alone grew its vector ten times, requesting 122,760 bytes cumulatively, including 61,440 bytes for its final allocation. The retained status validator dispatches lexical functions to `lexical_replay::validate_with_index`. Its ordinary driver calls `with_budget`, which can build the arena on the active builder payer. The separate invocation branch calls `invocation::with_backing`. [Status dispatcher](../../../../src/cleanup_plan/replay/expression_facts/receiving/retained/held_status_invocation.rs) · [Lexical dispatcher](../../../../src/cleanup_plan/replay/lexical_replay.rs) · [Ordinary driver](../../../../src/cleanup_plan/replay/lexical_replay/ordinary.rs) · [Fact producer](../../../../src/cleanup_plan/replay/expression_facts.rs)

## Measurement

Each fresh process calls `project::with_authenticated_project` with the original manifest and an empty callback. The two successor fixtures use their checked-in bootstrap modules. A Rust global allocator delegates to `System` and collects native stacks during that call. An allocation counts when the stack contains `Arena::reserve_next` and exactly one of the invocation or lexical dispatchers. The sampler follows returned pointers through deallocation. Peak counts simultaneous live requested bytes for these node vectors, including overlap during replacement. Every tracked allocation was freed and none was reallocated.

The success runs scan every allocation size. Separate runs return a null allocation at one of 36 recorded growth ordinals. Each reached the same allocation prefix, returned `SPX-H006` naming the expected function and released all previously acquired node vectors. These are physical allocator refusals. The measurement does not establish a logical payer floor, the order in which individual keys and payloads drop, or an improvement from sparse storage.

## Provenance and reproduction

The measured default-feature dev rlib had SHA-256 `5687b94f52c9ff827a10010f1f20ec89eaf3cddacda45301fde24ee3be740a33`. The library was built in a shared working checkout during other edits. No clean source revision was recorded for that artifact. The receipt pins the three manifests, all their declared application sources and the checkout sources for their transitive bundled standard dependencies. The measured rlib hash binds the dependency bytes compiled into the binary. [Fixture hashes, allocation-trace digests and refusal ordinals](receipt.json)

The host was macOS 26.5.1 (25F80), Darwin arm64. Homebrew rustc 1.98.0 (`88d9e12ae`, LLVM 22.1.8) and Cargo 1.98.0 (`797e8a9bc`) built the library with one job, dev and test debug information disabled, incremental compilation disabled, and no explicit `RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS` or `RUSTC_WRAPPER`. The probe was verified with Python 3.14.2 and Apple LLVM nm 21.0.0. It links the existing dev library with frame pointers enabled for the probe, resolves exact demangled production symbols and adjusts their addresses for ASLR. Missing or ambiguous symbols fail the check. Optimized or stripped builds may lack the required frames.

Run from the repository root with Python 3.11+ and the Xcode command-line tools. Use the existing library when available. The Cargo command builds a comparable dev library on the same toolchain.

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/maintenance}"
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
  cargo build --locked --offline -p semaprax --lib
python3 docs/evidence/expression-fact-arena/opt946/measure.py "$CARGO_TARGET_DIR/debug/libsemaprax.rlib"
```

The runner reports the supplied rlib hash, links a temporary executable beside it and verifies fixture hashes, ordered growth-trace digests, peak bytes and exact refusal outcomes. A matching measurement from a different library hash is a new observation. [Runner](measure.py) · [Allocator probe](probe.rs)

## Sparse backing comparison

The scratch prototype replaced the inline call payload with a private ordinal per expression and allocated the actual call payloads in a second vector. It preserved the borrowed distinction between a missing expression, a present non-call, and a present call. Reset and destruction drained keys and their payloads in insertion order, keeping both cleared allocations available for invocation reuse. [Measured prototype patch](sparse-alt.patch)

All six authenticated Projects retained their exact Project revisions and semantic graph SHA-256 digests. Both builds used the existing 128 MiB builder cap, and outer builder debits matched on every Project. The allocation columns combine node and payload vectors across both replay routes. Child-ledger debits come from the production profiler and include the actual cleanup replay debits. They are reported separately from the outer builder debits to avoid counting settlement twice. [Comparison receipt](receipt.json)

| Project | Allocation requests, before → after | Requested bytes, before → after | Peak live arena bytes, before → after | Child-ledger debits, before → after |
|---|---:|---:|---:|---:|
| Calculator | 16 → 23 | 20,760 → 11,272 | 11,520 → 5,952 | 13,190,113 → 13,248,169 |
| Catalog | 100 → 151 | 330,480 → 172,368 | 46,080 → 22,656 | 135,364,466 → 136,930,390 |
| ShiftSim | 136 → 196 | 510,360 → 264,736 | 99,840 → 51,344 | 220,374,899 → 222,273,655 |
| Synthetic `calls64` Project | 11 → 18 | 61,680 → 37,928 | 46,080 → 23,808 | 47,400,586 → 47,529,808 |
| Synthetic call-free Project | 10 → 10 | 30,960 → 14,448 | 23,040 → 10,752 | 8,294,790 → 8,348,508 |
| Synthetic call-dense Project | 9 → 16 | 15,600 → 16,424 | 11,520 → 10,496 | 4,391,148 → 4,445,308 |

The measured prototype stays out of production. Peak arena backing fell on all six fixtures, while child-ledger and inclusive cleanup validation debits rose on all six. The call-dense fixture also requested more physical arena bytes cumulatively. Synthetic Projects use byte-exact sources and manifests embedded in the receipt. The `calls64` expression is wrapped in a canonical Project with a scalar export and a test module. The call-free fixture stresses arithmetic expressions, and the call-dense fixture nests 32 calls around a zero-argument call. [Comparison receipt](receipt.json)

The isolated teardown test extracts the candidate's actual lookup and drain methods from the authenticated patch and substitutes observable key and payload destructors. It checks lookup presence, borrowing, key-then-payload order across 99 partially built prefixes that unwind, and cleared capacity reuse under alternating sizes. The application probe separately injects 36 baseline and 56 candidate allocator refusals at recorded node and payload growths. This includes every growth in the three synthetic Projects, covering 60 node and 14 sparse-payload growths, and 18 sampled growths in the application Projects. All 92 cases reach the expected growth prefix, return the recorded `SPX-H006`, and release every tracked vector without reallocation. The allocator probe observes vector lifetimes. [Isolated drop-order test](drop_order.rs) · [Allocator probe](probe.rs)

### Isolated logical reservation control

A local source-linked harness used the exact baseline and patched arena growth methods with the original reservation code and HIR layouts. It started with an initialized `FactCapacity` and published two test slots after successful storage. The values below cover those local growth frontiers. The comparison runner replays the separate Project records above. [Comparison receipt](receipt.json)

| Arena slots | Exact debit, before → after | Debit before the last request was refused, before → after |
|---|---:|---:|
| Two non-call slots | 496 → 1,208 | 256 → 936 |
| Two call slots | 496 → 2,736 | 256 → 2,592 |

Both the active builder payer and the Selected physical reservation admitted the exact debit and admitted one extra byte with a one-byte floor. One-short, zero, and exact with the reserved byte refused. A zero-byte reservation retry stayed refused. In the sparse two-call control, the second payload replacement requested 144 bytes with the first payload still present. The refused retry preserved that payload and the already acquired node capacity.

### Whole producers and invocation scope

The [scope probe](scope.rs) exercises the historical baseline and the same
six-file candidate. It uses four functions in source order. Two blocks
return a parameter or a literal, one nests three calls around a literal,
and the entry calls `leaf(nested())`. For each function the
probe runs ordinary builder-backed `with_budget`, physically reserved
`with_budget` with legacy errors and physically reserved `paid_arena` with
Selected errors. Every successful arena must match the independent tree
producer entry by entry, including non-calls, callee and instance IDs,
argument order and type arguments.

| Function | Work units per route | Ordinary debit, baseline → sparse | Physical debit including setup, baseline → sparse |
| --- | ---: | ---: | ---: |
| leaf | 207 | 3,496 → 4,208 | 12,020 → 12,732 |
| nested | 677 | 8,800 → 12,032 | 17,324 → 20,556 |
| tiny | 207 | 3,496 → 4,208 | 12,020 → 12,732 |
| main | 339 | 5,296 → 7,552 | 13,820 → 16,076 |

The two physical routes had identical exact debits. On each build all
4,290 smaller work limits refused without exhausting the enclosing byte
budget. Exact bytes and exact plus a reserved byte passed. One short,
exact with a one-byte floor, and zero refused. A refused enclosing ledger
also refused the zero-byte retry. Each physical route separately exercised
zero, one-short and exact local limits under an ample enclosing budget.

The whole ordinary `validate_program_context` call reproduced those outer
byte boundaries. The last request cost 121 bytes in both builds. A one-byte
shortage left 120 available. The [baseline](scope-baseline.txt) and
[candidate](scope-candidate.txt) include allocation observations through
destruction. Input HIR, reference trees, the outer ledger and the allocator
observer were prepared outside the measured operations.

| Complete ordinary invocation | Baseline | Sparse |
| --- | ---: | ---: |
| Cumulative ledger debit | 512,778 | 526,354 |
| Allocations | 495 | 498 |
| Reallocations | 100 | 100 |
| Cumulative requested bytes | 46,814 | 46,358 |
| Peak live requested bytes | 6,734 | 6,510 |
| Live bytes after drop | 0 | 0 |

The invocation controls warm the backing on the first two functions.
Foreign budgets, foreign programs, nested ledgers and expired ledgers
must leave the empty backing and function ordinal intact. The nested
ledger spends zero and poisons the original scope. Unwinding a lease
returns empty storage and the next function succeeds. Repeating either
a call ID or a non-call ID in a postcondition reproduces the tree error
and returns no partially constructed backing.

The depth controls wrap the two entry calls in synthetic HIR blocks.
Each of the three routes visits chains of 513, 514 and 515 expressions,
with and without the outermost ID repeated at the innermost call. The
independent tree accepts unique chains through 514 and reports the repeated
ID at those same depths. At 515 the depth refusal precedes the final
identity check in both cases. The probe checks the complete diagnostic,
the Selected receipt's identity operands, and every successful fact against
the tree. It measures each producer through destruction, including the
conversion of Selected errors to diagnostics. The `exact` column on these
rows records the observed debit under an ample budget. The synthetic
inputs exercise the collector only and make no claim about source admission.

All 18 boundary cases matched on outcomes and work. Every sparse debit
increased. For the unique 514-expression chain on the ordinary route,
both builds spent 103,860 work units. Peak live requested bytes fell from
201,284 to 102,980, while the debit rose from 858,730 to 869,418 and
the allocation count rose from 22 to 24. Both runs freed all measured bytes.

### Selected scalar replay

The [session probe](selected_scope.rs) uses the frozen tree's primitive
fixture to expose the four checked functions as a module. This test
projection has no workspace authentication or renewal authority. The
meter starts before acquiring the paid report and physical reservation.
It covers preparation, indexing, the full `validate_scalar_paid` caller,
and destruction after `finish_paid` or refusal. Each function runs in
its own session and all four also run in source order on one cumulative
owner. Successful completion must return the original ledger. After a
validation error, a retry must return `Failed` with the same remaining
work and ledger before the probe publishes the original refusal.

Each session runs ten cases. Exact work, local bytes and enclosing bytes
pass together, as does one extra enclosing byte with a one-byte floor.
Reserving a byte at the exact enclosing limit or removing one byte from
either budget yields a paid refusal. Only the enclosing shortages trip
the outer ledger. Zero bytes at either boundary prevent report acquisition.
Zero work and one-short work refuse after report acquisition. In the
transcripts, `work` and `local` report the successful return values and
are zero placeholders on refusal. The enclosing `debit` and allocation
measurements cover failures too.

| Session | Work units | Debit, baseline → sparse | Peak live requested bytes, baseline → sparse |
| --- | ---: | ---: | ---: |
| leaf | 3,642 | 435,246 → 436,214 | 71,617 → 71,489 |
| nested | 18,157 | 971,993 → 980,185 | 75,508 → 75,284 |
| tiny | 3,578 | 432,182 → 433,150 | 71,617 → 71,489 |
| main | 12,264 | 760,019 → 765,539 | 74,025 → 73,913 |
| Combined | 37,494 | 2,571,031 → 2,586,679 | 75,506 → 75,282 |

Across the combined session the sparse design saved 1,072 cumulative
requested bytes (530,715 → 529,643) but raised the charge by 15,648 bytes.
Allocations rose from 747 to 752 with 150 reallocations in both runs.
Every case released all observed allocations. All 50 outcomes and the
successful work counts matched between builds.

### Alternating demand within a single invocation

The [alternating probe](alternating.rs) builds a nine-function scalar program.
The functions contain 0, 64, 0, 16, 0, 128, 0, 64 and 0 calls in source
order. Balanced additions combine the calls. The complete sequence has 826
expression identities, including the nine body blocks, and 272 call facts.
Each lease matches the independent tree entry by entry. After each release,
the probe checks cleared keys, payloads, roots and frames. It also checks
that the node, payload and frame buffers keep their addresses and capacities
when the next function fits the previous maximum.

| Scope | Debit, baseline → sparse | Allocations | Reallocations | Requested bytes | Peak live bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Nine leases | 1,121,721 → 1,413,657 | 16 → 24 | 0 → 0 | 124,753 → 77,641 | 93,189 → 53,253 |
| Ordinary invocation | 269,900,923 → 270,484,373 | 32,657 → 32,665 | 8,995 → 8,995 | 4,636,221 → 4,589,109 | 773,165 → 749,613 |
| Selected session | 122,529,742 → 123,394,406 | 36,749 → 36,776 | 5,381 → 5,381 | 6,805,874 → 6,704,786 | 690,953 → 667,401 |

Each row is a separate measurement. The resolved program, comparison trees
and Selected context were prepared outside the corresponding observations.
All observed allocations were released. Lease work matched at 221,751
units and Selected work matched at 3,644,858 units. Both builds passed the
six ordinary and ten Selected boundary cases. The [baseline](scope-baseline-alternating.txt)
and [candidate](scope-candidate-alternating.txt) transcripts give the exact
refusal prefixes. Reusing the buffers reduced peak bytes while cumulative
charges still rose in all three scopes.

### Minimal collectors and borrowed lookups

The [lookup probe](lookup.rs) removes block wrappers after resolution to
isolate one-key and all-call trees. Only the collectors see those bare
tails. This does not establish that the modified roots pass full semantic
validation. Four functions across three producer routes matched on 1,266
short work limits and exercised the same ledger boundaries as the block cases.

For each of 13 functions across the two populations, the probe compares
paid entries with an independent tree and adds one absent key. Direct
prefix lookup, receiving lookup and the arena lookup must distinguish an
absent key from a non-call and return the identical borrowed payload for a
call. That gives 2,532 lookup outcomes per build.

The [baseline](scope-baseline-lookup.txt) and [candidate](scope-candidate-lookup.txt)
measure construction, reads and teardown together. Oracle construction and
the missing key are outside the measurement. Work matched in both populations.

| Population | Work | Allocations | Requested bytes | Peak live bytes | Ledger charge |
| --- | ---: | ---: | ---: | ---: | ---: |
| Bare tails | 2,165 | 11 → 14 | 2,010 → 1,914 | 1,034 → 1,034 | 20,894 → 32,286 |
| Alternating | 1,510,296 | 67 → 94 | 267,121 → 166,033 | 93,189 → 53,253 | 3,576,421 → 4,925,181 |

### Status lookup and error priority

The [status probe](status.rs) uses the 64-call fixture from the retained
lookup tests. The main function has 385 status rows. Both builds report a
39-row minimum for the retained session. The probe reads that threshold
through a private constant in the historical build. The valid program
exercises the ordinary caller with an active builder and a nonempty arena.
It passes at the exact limit and with one extra byte reserved as a floor.
The one-short, reserved-short and zero limits all refuse.

| Whole valid invocation | [Baseline](scope-baseline-status.txt) | [Candidate](scope-candidate-status.txt) |
| --- | ---: | ---: |
| Ledger charge | 21,235,173 | 21,557,519 |
| Allocations | 22,809 | 22,816 |
| Reallocations | 4,210 | 4,210 |
| Requested bytes | 3,737,755 | 3,615,891 |
| Peak live bytes | 1,012,241 | 951,313 |

The probe independently corrupts the first, middle and last propagated
calls at rows 0, 192 and 378. Each position gets an absent ID containing
NUL and UTF-8, an existing non-call ID, a different callee and a repeated
row. Each mutation is undone before the next case.

* Full replay rejects all twelve inventories before retained lookup. It
  matches the required-status check on code, severity, message, path, span
  and help. The full charge is 2,844,157 versus 2,966,293 in every case.
* The immediate status receiver runs separately on a newly built arena.
  It matches the independent tree on all six fields and distinguishes the
  four errors at each position. This measures the receiver and its arena
  through teardown. The oracle is outside the measurement.

The malformed programs give no evidence of lookup after a failed inventory
check. Neither route leaves live allocations in the observation.

### Which reservations explain the increase?

The [phase totals](attribution.tsv) reconcile the change in ordinary replay
charges for all three fixtures. Values below are candidate minus baseline
in bytes. Storage counts every paid replacement, including the payload
vector. The node column covers the extra per-key controls, including
ordered destruction. Payload controls include growth. The last group
covers headers, reset, receiving and release.

| Fixture | Storage | Node controls | Payload controls | Lookups and iteration | Other | Net |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Small | −456 | 3,264 | 2,736 | 4,096 | 3,936 | +13,576 |
| Status | −121,864 | 212,432 | 26,480 | 203,234 | 2,064 | +322,346 |
| Alternating | −47,112 | 224,672 | 106,624 | 290,650 | 8,616 | +583,450 |

For the status fixture, 781 keys each incur 272 additional bytes. That
alone exceeds the storage saving. The 449 successful slot lookups add
101,474 bytes, seven returning lookups add 1,792 and two paid entry walks
add 99,968. Changing vector growth alone leaves both recurring costs.
A replacement design needs to address how each key is destroyed and how
each borrowed result is obtained while retaining the original payer.

The [attribution probe](attribution.py) inserts trace points in separate
private builds at the arena array, replay budget and ordinary receiving
boundaries. It compares each successful ledger total with its uninstrumented
transcript and checks that the difference in traced charges accounts for
the full difference in totals. Untraced charges are equal across layouts
within each fixture. The trace cannot establish allocation counts or peak
memory. Those figures come from the separate runs above.

The verifier also compares the order of reservations common to both runs.
The saved local traces matched for 1,478 events in Small, 78,531 in Status
and 1,237,325 in Alternating. It hashes the phase and byte count as events
arrive. For arrays it compares element counts so the layout can change.
For the four receiving and release charges affected by arena width, it
compares phase order and leaves the amounts in the invoice comparison.
Sparse-only events contribute to the invoice but have no baseline position.
This checks the traced reservations on successful replay. It cannot prove
destructor order or where a shorter budget would fail.

Run `python3 -B docs/evidence/expression-fact-arena/opt946/test_attribution.py`
for synthetic controls covering reordered operations, equal-total changes,
invalid array sites and an unexplained invoice difference.

To generate a fresh TSV in a scratch directory, run
`python3 -B docs/evidence/expression-fact-arena/opt946/attribution.py "$OPT946_SCRATCH"`.
Raw events use temporary files on that disk. Only changed phase totals
and counts appear in the TSV.

### Reproduce the scope checks

To check the saved outcomes, work counts, diagnostic comparisons and
invocation limits without a build, run
`python3 -B docs/evidence/expression-fact-arena/opt946/scope.py --check-recorded`.
This mode compares transcripts only. It does not reproduce the measurements.
It checks each allocation record for balanced allocation and release, zero
live bytes, a possible peak and a valid observer. Each producer needs its
own allocation record. The two status measurements must both be present.
For each ordinary invocation the one-short and reserved-floor refusals
must each request the exact invoice less the amount already paid. The
zero-limit request must be positive and no larger than the exact invoice.
These checks constrain the reported payments without reconstructing the
full sequence of reservations.
Session success must agree on local and enclosing charges under ample,
exact and reserved-floor limits. The checker also requires the scope and
duplicate-ID outcomes. It allows allocation sizes to differ across builds.

Run `python3 -B docs/evidence/expression-fact-arena/opt946/test_scope.py`
to exercise the reader offline. It deletes and duplicates each baseline
row in turn, corrupts every allocation observation, and checks that field
ordering and changes to consistent byte totals leave the comparison intact.

The local measurements used Homebrew Rust 1.98.0 on Darwin arm64 and
the original dev dependencies with workflow profiling. Direct rustc
builds used the pinned Rust tree and private harness attachments. Both
runs replayed byte for byte. All 5,887 files under `src` in each build
matched the corresponding prepared probe tree. The following Cargo
runner recreates the source trees in fresh directories on the build disk.
It prints the scratch path and retains all eight transcripts for inspection.

```sh
python3 -B docs/evidence/expression-fact-arena/opt946/scope.py \
  "${OPT946_SCRATCH:?set to an existing scratch directory}"
```

These fixtures still show higher ledger charges. A favorable complete
invoice, broader hostile inputs and
application qualification remain open. No production cap or implementation
changed.

### Reproduce the comparison

The baseline sources were frozen against Git `767f3ed999b1a4685638c1df9afc19b2f4cb797c`. The candidate differs by the six sources listed in the receipt. The patch SHA-256 is `633dbd914af1609df302acc949b561eaf9e2c13dee3ff511c614026448194299`. Both measured rlibs used default features plus `unstable-workflow-profiling`, with the Darwin arm64 host, Rust, Cargo, Python and `llvm-nm` versions above. Direct rustc builds used the dev-profile Cargo invocation, shared dependency artifacts and the same generated diagnostic inventory. The Cargo commands below build comparable instrumented rlibs from the bound sources and generate each build's inventory. The runner prints each actual artifact hash alongside the measured one. A matching result on different artifact bytes is a new observation. [Comparison receipt](receipt.json)

From the repository root, set `OPT946_SCRATCH` to an existing directory on the project build disk. This creates detached source directories from the Git object. The first Python command verifies all six baseline and candidate SHA-256s, applies and reverses the patch in a temporary directory, and runs the isolated test without building the compiler.

```sh
set -eu
set -o pipefail
evidence="$PWD/docs/evidence/expression-fact-arena/opt946"
scratch=$(mktemp -d "${OPT946_SCRATCH:?set to an existing scratch directory}/sparse.XXXXXX")
base=767f3ed999b1a4685638c1df9afc19b2f4cb797c
python3 "$evidence/measure.py" --verify-sparse-patch "$scratch"
mkdir "$scratch/baseline" "$scratch/candidate"
git archive "$base" | tar -xf - -C "$scratch/baseline"
git archive "$base" | tar -xf - -C "$scratch/candidate"
(cd "$scratch/candidate" && git apply "$evidence/sparse-alt.patch")
for variant in baseline candidate; do
  (cd "$scratch/$variant" &&
    CARGO_TARGET_DIR="$scratch/$variant/target" TMPDIR="$scratch" \
      CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 \
      cargo build --locked --offline -p semaprax --lib --features unstable-workflow-profiling)
done
python3 "$evidence/measure.py" --compare-sparse \
  "$scratch/baseline/target/debug/libsemaprax.rlib" \
  "$scratch/candidate/target/debug/libsemaprax.rlib"
```

`--compare-sparse` accepts existing rlibs and checks the exact fixture hashes, growth traces, peaks, recorded refusal prefixes, Project and graph identities, and measured reservation totals. Use `--build-root` when both supplied rlibs use dependency artifacts from a shared `debug` directory. [Comparison runner](measure.py)
