# Compiled source-audit transport V1

Audience: compiler contributors and reviewers.

Status: the three existing audit owners passed at `80099513c` on Rust 1.97.1.
Compiler peak reduction remains open. [OPT #798](https://github.com/wavect/semaprax/issues/798)

The HIR boundary, workspace projection and native interop layout audits retain
all live Rust snapshots as compile-time include_str! inputs. Their complete
original include occurrence order, repetitions, separators, forbidden predicates,
role classifier and static negatives are unchanged. No runtime filesystem read
of Rust source or authority is added.

A small local audit_source_join macro holds immutable &[&str] pieces and joins
at the same existing unmeasured audit invocation. Nested joins borrow temporary
Strings until the enclosing join finishes. Owning locals keep those strings
alive across the existing borrowed tuple/facade calls. No const/static consumer
requires a flattened literal. No new test binary, generic runtime cache or
framework exists. Original full source before-images and exact transport
substitutions are externally replayed; no flattened old corpus is embedded as
a binary oracle. Tiny cross-piece UTF8/NUL/CRLF equality assertions live in the
same original three owners.

Authority metadata generation normalizes only the exact declared test macro
for its existing literal-inventory grammar. Actual current source bytes remain
unmodified in the metadata and at runtime. The original classifier, production
forbidden predicates and six negative controls remain; chunk paths/literals,
multiplicity and production/test roles must equal the complete prior manifest.
Every production file length/hash remains exact. Existing source inverse domains
require a complete next->component view before prior-source assertions.

The direct include occurrence sums (before macro alias repetition) were
10,425,492 HIR bytes, 8,078,363 workspace bytes and 15,244,999 interop bytes at
b5eca55b96890e1a815f0d8d9e7b42c78d743b07. They belong to integration/interop
harness compilations, not the library unit artifact. These sums explain no
previous unit RSS refusal. New runtime String allocations happen only in the
standalone source/layout audit owners, outside ACTIVE and allocation observers;
this is no production cost or savings claim. Actual build memory comparison,
resource policy, all benchmark gates and full help remain separate and unchanged.

## Production library bootstrap

The measurements use the same source at `80099513c`, Rust 1.97.1
`8bab26f4f`, and macOS 26.5.1 on an 18 GiB arm64 host. Cargo used one worker,
offline locked dependencies, private SSD targets, optimization level 0,
debug info disabled, and incremental compilation disabled. The sampler
preserved Cargo's jobserver descriptors. Peak RSS is the operating system's
high-water reading for the primary library `rustc` process.

| Build scope | Setting | Peak RSS (bytes) | rustc seconds | Cargo seconds |
| --- | --- | ---: | ---: | ---: |
| Fresh private target | 256 codegen units | 4,666,556,416 | 102.46 | 234.21 |
| Fresh private target | 64 codegen units | 5,367,201,792 | 101.64 | 225.38 |
| Fresh library, shared dependencies | 256 codegen units | 4,990,140,416 | 101.72 | 102.62 |
| Fresh library, shared dependencies | 512 codegen units | 4,957,962,240 | 102.42 | 103.14 |
| Fresh library, shared dependencies | 256 units, default page decay | 5,098,864,640 | 102.12 | 107.48 |
| Fresh library, shared dependencies | 256 units, immediate page decay | 5,211,455,488 | 109.96 | 115.96 |

The fresh-target builds used `cargo build --locked --offline --lib -p semaprax
--jobs 1` with `CARGO_PROFILE_DEV_CODEGEN_UNITS` set per arm. The shared-dependency
builds used `cargo rustc` with an explicit final codegen-unit argument. Both
allocator runs passed identical compiler arguments and used the existing
jemalloc allocator. The second set `dirty_decay_ms:0,muzzy_decay_ms:0` for the
compiler process only. The two allocator builds produced byte-identical
library archives. [jemalloc options](https://jemalloc.net/jemalloc.3.html)

The 256-unit fresh-target compiler was in MIR borrow checking at its first
4 GiB RSS observation. In the shared-dependency default-allocator build, a
one-second stack sample started at 43.00 seconds with 4,991,778,816 bytes RSS.
The sampled RSS reached 5,057,740,800 bytes at 43.23 seconds. That stack showed
crate metadata encoding. A later sample also showed monomorphization
collection under metadata encoding. The 512-unit result differs from its
matched baseline by less than the variation between the 256-unit builds.

The 64- and 256-unit fresh-target builds produced byte-identical calculator
source, graph JSON, C11, Core Wasm, and unknown-call diagnostics. Their emitted
C11 ran at `-O0` and `-O2`, and Core Wasm ran in Node, all returning 42.
The HIR, workspace, and native interop audit binaries discovered 11, 505, and
249 tests respectively. Each original audit selector discovered and passed
exactly one test. The source-authority unit tests, current source-pin producer
check, and scoped production Clippy passed.

## Full library-test link attempt

The legacy and v0 symbol-mangling builds at
`435894a09f95f12046cc51e1df2d71b1a750eff2` requested the complete library
test binary on the same 18 GiB macOS arm64 host and Rust 1.97.1. Both used
`cargo test --locked --offline --jobs 1 -p semaprax --lib --no-run` with fresh
private SSD targets, 256 codegen units, optimization level 0, no debug info
or incremental compilation, and serial rustc front end and LLVM backend.
The measurement wrapper preserved Cargo's jobserver descriptors. The
captured primary rustc commands differed only in their target paths and
mangling mode.

| Mangling | Cargo wall seconds | rustc seconds to exit | Peak sampled rustc RSS before exit | Last completed rustc pass reported |
| --- | ---: | ---: | ---: | --- |
| legacy | 194.56 | 14.12 | 2,128,035,840 bytes | `crate_injection` |
| v0 | 185.10 | 19.60 | 3,009,216,512 bytes | `finalize_macro_resolutions` |

The host guard terminated each rustc after three consecutive samples of
macOS memory pressure level 2. The v0 arm completed macro expansion in
17.73 seconds, at 2,859,286,528 bytes of RSS. Both stops preceded
monomorphization and symbol mangling. These sampled peaks describe
different incomplete phases. Neither arm linked a new executable, so this
pair cannot establish a memory improvement or test inventory parity.
The 14 source-authority tests and current source-pin check passed separately.

## Current full library-test codegen-unit comparison

At `f0bae5b682351de082219c2053d59c34e855d2ba`, the same 18 GiB host
and Rust 1.97.1 targeted the complete library-test artifact sequentially.
The builds reused cached dependency artifacts and forced fresh primary
compilations through `cargo rustc --locked --offline --jobs 1 -p semaprax
--lib --profile test -- -Ccodegen-units=N`. Both used optimization level 0,
zero debug info, no incremental compilation and a measurement wrapper that
passed through Cargo's jobserver descriptors. The captured primary rustc
arguments differed only in the artifact suffix and codegen-unit count.

| Codegen units | Cargo wall seconds | rustc seconds | Kernel rustc peak RSS (bytes) | Sampled peak elapsed seconds |
| --- | ---: | ---: | ---: | ---: |
| 256 | 91.81 | 90.68 | 6,489,948,160 | 30.88 |
| 64 | 87.18 | 86.52 | 7,026,163,712 | 28.57 |

The host guard stopped both compilers after three consecutive one-second
samples at macOS memory pressure level 2. The one-second stack capture
starting at 30.44 seconds in the 256-unit arm placed its sampled peak
inside HIR type checking. That phase precedes code generation. The two
incomplete runs cannot establish a causal codegen-unit saving or linked
test inventory parity.

The previously linked five-worker library-test artifact for the same
source tree listed 11,533 tests and zero benchmarks. Its complete test-list
SHA-256 was
`9973fc3af0904d041236fe417d0141677279c46e2a5d333dd1f5d73b76f41109`.
All ten byte-traversal receiver tests passed on that artifact, including the
complete immediate predecessor and its inverse. The 14 source-authority
tests passed independently. The remaining bootstrap comparison needs two
successful one-worker builds with exact executable inventories and an
intervention that targets the measured high-water phase.

## All-features link attempt at `1fe13fc79`

Two fresh private targets requested the whole all-features library test
artifact on the same 18 GiB macOS arm64 host and Rust 1.97.1. Both builds ran
with one Cargo worker, optimization level 0, 256 codegen units, no debug
info, no incremental compilation, and a serial rustc front end and LLVM
backend. The primary compiler commands differed only in target paths and
symbol mangling. The sampler checked system memory pressure about once
per second and retained phase events and sampled process-group RSS.

| Mangling | rustc seconds to exit | Peak sampled group RSS | Last completed rustc pass |
| --- | ---: | ---: | --- |
| legacy | 37.72 | 4,092,428,288 bytes | `emit_ast_lowering_delayed_lints` |
| v0 | 26.46 | 3,419,619,328 bytes | `complete_gated_feature_checking` |

The host guard stopped both compilers after three consecutive checks at
macOS memory pressure level 2. Both stopped before monomorphization and
symbol mangling. These peaks cover different incomplete front-end
intervals. Executable inventory parity and a completed memory comparison
remain unverified.

## Completed library-test allocator comparison at `a9f844ebf`

Both builds linked the complete library-test executable on macOS 26.5.1
arm64 using Rust 1.97.1, one Cargo worker, 256 codegen units, no debug info
or incremental compilation, and an external SSD target. They used identical
primary `rustc` arguments and source bytes. The second primary compiler
accepted `_RJEM_MALLOC_CONF=narenas:1,tcache:false,confirm_conf:true`. Cargo
reused dependencies in that arm, so the table compares primary rustc time.

| Allocator | rustc seconds | Kernel peak RSS (bytes) | Kernel peak footprint (bytes) |
| --- | ---: | ---: | ---: |
| Default | 320.58 | 7,248,510,976 | 16,940,758,648 |
| One arena, thread cache disabled | 399.25 | 7,929,528,320 | 16,865,080,880 |

The one-arena configuration raised peak RSS by 681,017,344 bytes and took
78.67 seconds longer. Its footprint peak differed by less than 0.5%.
Both runs completed at macOS memory pressure levels 1 and 2. Stack samples
place the high-footprint interval in LLVM code generation in both arms.
The structured pass log and a separate stack sample also record HIR type
checking and MIR borrow checking before code generation. RSS and physical
footprint are distinct macOS measurements.

The complete executables were byte-identical. Their SHA-256 is
`cc70443f858dc40d0a41aabaeffadd02e36e63c0a30432d1892da8903bbba953`.
The identical inventory has 11,568 tests and zero benchmarks, with SHA-256
`5f0ad5bed4bb78352e4d6b8bc43018750aae4e57e235373b917fe0d8b89a98e4`.
The default build passed all 18 selected traversal and source-custody checks.
The allocator experiment leaves the build configuration unchanged and
establishes no compiler memory reduction or live-agent efficiency gain.

### Serial LLVM comparison

The same Rust 1.97.1 checkout and one-worker profile also linked with
`-Zno-parallel-backend` and the default allocator. The primary compiler
arguments differed in that flag and Cargo's output suffix. The compiler
took 415.35 seconds and reached 7,926,366,208 bytes of peak RSS and
16,947,181,176 bytes of peak physical footprint. The footprint was within
0.04% of the default, with 677,855,232 bytes more peak RSS and 94.77 seconds
more compiler time. A stack sample during LLVM code generation recorded
15.8 GiB of peak physical footprint. The complete test inventory was
byte-identical to the baseline. This experiment leaves the default build
profile in place.


### Completed symbol-mangling comparison at `a9feaa138`

The matching default-feature libtest builds used Rust 1.97.1 on the same
18 GiB macOS arm64 host. Each ran one Cargo job with the test profile at
O0, 256 codegen units, debug info disabled and no incremental compilation.
The two primary compiler commands differed only in their output suffix
and symbol-mangling mode. Both built a fresh primary crate. Cargo reused
the dependency artifacts for the second arm.

| Mangling | rustc wall seconds | Kernel peak RSS (bytes) | Kernel peak footprint (bytes) | Distinct-symbol partition seconds |
| --- | ---: | ---: | ---: | ---: |
| Legacy | 410.19 | 6,580,273,152 | 16,860,902,960 | 14.77 |
| v0 | 425.08 | 5,461,114,880 | 16,955,602,576 | 14.28 |

Legacy increased peak RSS by 1,119,158,272 bytes and reduced peak physical
footprint by 94,699,616 bytes (0.56%). Both reached macOS memory pressure
level 2, and the measured distinct-symbol partition pass took slightly
longer under legacy. These readings do not establish a lower-memory
build profile. The phase timings do not locate the kernel footprint peak.

Both binaries listed the same 11,568 tests and zero benchmarks, with
identical inventory SHA-256
`5f0ad5bed4bb78352e4d6b8bc43018750aae4e57e235373b917fe0d8b89a98e4`.
Each passed the same ten secondary byte-traversal tests. The legacy and
v0 binary hashes are
`64b022c058ad4e212ac4f4995b0ae7daa86797e74bbb52f78aecae392cb4d099`
and `29572840b1f946a158f9477c4929db0556e8be1b7fd95fe0d933df12290e7831`.
The experiment did not change the build profile.

## Matched workspace library tests at `d479cb1d4`

Two default builds and two builds with 32 codegen units completed the
`semaprax` library-test compile on the same 18 GiB macOS arm64 host.
Each used Rust 1.97.1, one Cargo worker, optimization level 0, zero debug
info and no incremental compilation. Dependencies were warm and each
primary compiler invocation was fresh. The 32-unit builds used the same
library-test dependency bytes as the workspace-first default build.
Their primary rustc arguments differed in the codegen-unit setting and
Cargo output identities and paths.

| Test codegen profile | rustc wall seconds | Peak physical footprint (bytes) | Peak RSS (bytes) |
| --- | ---: | ---: | ---: |
| Default, repeat 1 | 424.44 | 17,533,630,600 | 5,847,400,448 |
| Default, repeat 2 | 459.85 | 17,530,452,080 | 5,691,179,008 |
| 32 units, repeat 1 | 455.38 | 17,205,704,576 | 5,750,702,080 |
| 32 units, repeat 2 | 409.03 | 17,209,587,584 | 4,965,203,968 |

The 32-unit builds lowered peak physical footprint by 306–313 MiB
compared with the default builds on this host. Stack samples at 15 GiB
placed the high-footprint interval in LLVM code generation. These are
primary compiler measurements under shared-host load. The repeat changed
only the library-test unit's freshness. Workspace setup and application
token usage are outside the measurement.

All four workspace builds listed the same 12,799 tests across 15 library
test executables, with identical registered and ignored inventories.
Both 32-unit builds passed 58 focused assertions and generated the
identical 402,200-byte checked Lean transaction fixture, SHA-256
`495f770fcd168863a398554322ee12b62d71af2efb73b0ad62254c4dd1be1827`.
The complete Lean gate also reused the repeat build, checked all 53 axiom
sets and passed all four negative controls.

Separately, reusing the workspace library-test build for the Lean gate
saved 376.62 seconds of root compiler time by removing a duplicate
compile on this source.

For a one-worker library-test build, use a private target on the external
SSD and the pinned compiler:

```sh
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 \
  CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target/opt798" \
  cargo --config 'profile.test.package.semaprax.codegen-units=32' \
  test --locked --workspace --all-features --lib --no-run
```

The override changes 3 of 315 Cargo units for this library-test route.
The all-target test plan has the same unit graph and 160 roots as the
default plan, with the codegen override applied to 95 of 480 units. The
270-unit release build plan is byte-identical under the override. The
timing and memory comparison covers the root library-test compiler.

The subsequent `--all-targets --no-run` build finished in 8 minutes 26
seconds on the same private target. It linked or reused all 160 Cargo test
roots from the plan and reused all 15 library-test executables, with
unchanged registered and ignored inventories for those libraries. The
156 libtest executables registered 20,054 tests, including 251 ignored
tests. Cargo also built the four standalone benchmarks. The largest
sampled physical footprint across the 165 fresh compiler invocations was
1,740,736,864 bytes. None reached the host guard.

The build's exact binaries passed 27 literal-format tests and 15
selected-file tests, including the original LogLens acceptance corpus
at native O0 and O2. The all-target inventory reports discovery, while the
focused results report execution.

## Secondary byte traversal scalar-root recheck

The paid root selector from `9ae1e5e42` is present in main
`251292f72a22c5bbdfdf0e05d5d4623cd475a103`. The measured test build used
`d479cb1d4f676c2a3b3efe2c4f4fbc49cbf7bc44` with byte-identical Rust,
test and Cargo inputs, Rust 1.97.1, and the private macOS arm64 target
described above.

In the mixed fixture the original secondary receiver initialized its
fixed frame array 13 times. The current receiver initialized it eight
times. The selector was reached 11 times and charged 405 bytes each,
adding 4,455 bytes of cumulative reservation. Both receivers allocated
zero heap bytes in the observed replay window. These setup counts
leave wall-time impact and application admission unmeasured.

All 37 focused checks passed. They covered the whole immediate-predecessor
source inverse, paid and hostile replay, exact and short budgets, loan
precedence, the interpreter, native and Core Wasm traversal owners, and
warm-cache replay. At `d647fee42`, the [hosted compiler CI run](https://github.com/wavect/semaprax/actions/runs/47896554163)
passed the release gate. Its [Linux unit shard](https://github.com/wavect/semaprax/actions/runs/47896554163/job/146901833458)
passed all ten byte-traversal tests, closing [#935](https://github.com/wavect/semaprax/issues/935).
