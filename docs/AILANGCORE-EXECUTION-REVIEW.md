# What does it cost to execute the same recursive sum?

Status: Comparative review.

Audience: compiler engineers, runtime maintainers and authors of agent tools.

21 December 2026 · [Reproduction](../benchmarks/cross-language-v1/ailangcore/EXECUTION.md) · [Programs and results](../benchmarks/cross-language-v1/ailangcore/execution.json) · [Previous SDK study](AILANGCORE-REVIEW.md)

On one Apple silicon Mac, SEMAPRAX took 8.40 ms to launch a prebuilt
native sum program and collect its result. The corresponding AiVM
invocation took 13.13 ms. Repeating the operation through a WebAssembly
host cost more on both sides. The most useful change for agents was to
stop paying for a new Node process on every call. A [batch of twelve
SEMAPRAX calls](../scripts/target_review/SCALAR_BATCH.md) took 61 ms
instead of 729 ms for twelve separate invocations of the same host.

## Make the computation comparable

We pinned [AiLangCore/AiLang](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/README.md) at
`4d7b14311bff60a00511b48781fe965795a8fd64`, the [macOS ARM64 beta.58
archive](https://github.com/AiLangCore/AiLang/releases/tag/v0.0.1-beta.58)
and its bundled [AiVM version](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/sdk-runtime.toml). The questions
came from the open [Wasm](https://github.com/AiLangCore/AiLang/issues/10),
[native AOT](https://github.com/AiLangCore/AiLang/issues/11) and
[numeric](https://github.com/AiLangCore/AiLang/issues/184) issues. We
checked current source and ran release artifacts separately. An issue
can outlive the condition that prompted it.

The [upstream loop example](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/examples/bench/loop_compute.aos)
computes `sum(0) = 0` and `sum(n) = n + sum(n - 1)`. The sample ends in
a variable reference. In the packaged root launcher, file execution
looked for an exported `start` function. We kept the recurrence,
removed optional node IDs and added that entry to [the AiLang
application](../benchmarks/cross-language-v1/ailangcore/sum.aos).
[The SEMAPRAX application](../proofs/darwin-sum/sum.spx) declares
`i64`, two persistent IDs, an entry and a nonnegative argument contract.

| Argument | Independent sum | AiVM exit on this Mac | SEMAPRAX exit |
| ---: | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 |
| 7 | 28 | 28 | 0 |
| 64 | 2,080 | 32 | 0 |
| 128 | 8,256 | 64 | 0 |

All five execution routes below produced the expected integer for every
input. SEMAPRAX's interpreter agreed as well. The benchmark checks the
entire result and both process streams, including the low byte of the
AiVM result as the observed exit code. Looking only at 32 would lose most
of the value. The [AiVM Wasm runner](https://github.com/AiLangCore/AiVM/blob/03fd2993268efa0a61f6d55cb654c9e80cda00cf/src/examples/wasm_runner.c#L2469-L2490)
prints the integer and returns it. This matters when an execution
service treats every nonzero exit as a crash.

### Which compiler ran?

The archive provided two relevant launchers. With a private home and a
minimal system PATH, `ailang run original.aos --no-cache` at the archive
root reported `RUN001` for the missing entry. It ran the adapted
application successfully. The modular `bin/ailang run` returned 127 for
both source files in this environment. With `AILANG_BOOTSTRAP_COMPILER`
set to the root binary, the modular launcher reproduced the source
diagnostic and the correct result respectively. Running prebuilt
bytecode worked without that override.

The [CLI resolver](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/cli/ailang.aos#L728-L760) searches for a
bootstrap compiler. Its [run path](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/cli/ailang.aos#L1020-L1032)
selects the [VM](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/cli/runtime_invocation.aos) for bytecode.
The two can be tested independently. The [self-hosting
work](https://github.com/AiLangCore/AiLang/issues/191) and [recent
payload pinning](https://github.com/AiLangCore/AiLang/pull/201) give useful
context. Our root build establishes no self-hosting or native AOT claim
for AiLang. SEMAPRAX's [CLI probe](../scripts/surface_audit/CLI_COMPAT.md)
checks advertised features against real invocations. These experiments
extend that approach to actual build products.

## Time the deployed application

[Raw samples](../benchmarks/cross-language-v1/ailangcore/times.json)
cover ten fresh processes per route after one untimed invocation at 64.
Each route appeared in each execution position twice. Median absolute
deviation (MAD) describes the spread. Compilation was outside the clock.
All timed commands used the same macOS sandbox launcher.

| Program and host | Median ms | MAD ms | Input to host |
| --- | ---: | ---: | --- |
| SEMAPRAX linked arm64 | 8.40 | 0.29 | Mach-O executable |
| AiVM native runtime | 13.13 | 0.29 | AiBC1 |
| SEMAPRAX web package in Node | 63.47 | 0.70 | Core Wasm and generated JS |
| AiVM WASI in Node | 78.61 | 0.81 | VM Wasm and AiBC1 via stdin |
| AiVM browser build in Node | 93.09 | 0.42 | Emscripten VM and AiBC1 in its virtual filesystem |

The native pair compares two deployed execution strategies. The Wasm
runs share Node 24.15.0, with different adapters and initialization.
The browser payload used the [upstream call convention](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/scripts/test-wasm-golden.sh#L284-L295)
under Node. No browser, DOM or rendering was involved. These numbers
include process start, host setup, loading, checking where applicable,
execution and output collection. They say little about steady-state
arithmetic throughput, long-lived servers, other machines or compiler
speed. The [optimizer design](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/OPTIMIZATION.md) permits folding
and inlining. At input zero the native SEMAPRAX build eliminated the
helper entirely. Equal answers do not imply equal instruction counts.

### Count what travels

For input 64 the two human-readable fixtures took 134 tokens for AiLang
and 70 for SEMAPRAX with **both** o200k_base and cl100k_base. That is
47.8% fewer tokens for this spelling. The sources occupy 539 and 171
UTF-8 bytes respectively. These counts include indentation, scaffolding
and the final newline. They exclude prompts and generated files.
One example cannot predict costs across the languages.

| Deployment | Application bytes | Other local payload |
| --- | ---: | --- |
| AiVM on arm64 | 337 | 470,528-byte VM executable |
| AiVM WASI | 337 | 139,112-byte VM module |
| AiVM browser | 337 | 162,347-byte VM module and 77,493-byte JS adapter |
| SEMAPRAX native | 34,664 | Linked application, system libraries excluded |
| SEMAPRAX web | 302 | 49,490-byte generated JS, 845 bytes of HTML and metadata |

The 337-byte program can travel between VM hosts. Its cost is attractive
when many applications share an installed VM. The [publish
contract](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/AiLang-Publish.md) distinguishes shared and bundled
runtimes. SEMAPRAX emits directly runnable native code, with a larger
per-program footprint here. The small Core Wasm module still depends on
host functions. The packaged JavaScript dominates this particular web
deployment. Neither column includes Node, OS libraries or the benchmark
adapter.

## Inspect the actual host boundary

The [AiLang matrix](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Wasm-Limitations-And-Matrix.md) distinguishes
profiles for file, network and remote operations. A host should also check
what a particular binary asks for. The new [Core Wasm
reviewer](../scripts/target_review/WASM_SURFACE.md) validates and decodes
the module without instantiation, preserving ordered imports, resolved
types, memory limits, exported interfaces and automatic start behavior.

| Observed module | Imports | Exports | Memories | Automatic start |
| --- | ---: | ---: | ---: | --- |
| SEMAPRAX sum at 64 | 7 | 1 | 0 | No |
| SDK AiVM WASI | 10 | 5 | 1 | No |
| SDK AiVM browser | 51 | 22 | 1 | No |

The SEMAPRAX application declares no source capabilities. Its imports
provide arithmetic and failure handling. The two VM shells expose host
interfaces for programs beyond this sum. Counts alone say nothing about
the privileges a host actually grants. Exporting `_start` differs from
declaring an automatic start section. The tool can refuse either added
imports or automatic start and compare two builds even if both validate.

## Spend the startup cost once

The new [scalar batch host](../scripts/target_review/SCALAR_BATCH.md)
accepts one stable export ID and up to 256 ordered argument lists. It
preserves signed 64-bit values as decimal strings and accepts Booleans
without numeric coercion. It validates the complete request before calls
and returns a value or a domain and status code at each position. The
caller chooses a trusted local package. Its JavaScript executes with
the Node process's privileges. The read-only interface reviewer above
does not run that code.

The [batch study](../benchmarks/cross-language-v1/ailangcore/scalar_cost.json)
compares the same generated export at twelve nonnegative inputs from
0 to 254. Each round uses both strategies, alternating order across six
rounds. This separate experiment runs without the SDK sandbox.

| Strategy | Median ms | MAD ms | Combined bytes | o200k tokens | cl100k tokens |
| --- | ---: | ---: | ---: | ---: | ---: |
| Twelve separate calls | 729.19 | 2.89 | 2,944 | 1,329 | 1,329 |
| One batch | 60.99 | 0.36 | 392 | 173 | 162 |

One process and one authenticated instantiation serve all twelve calls.
The resulting 12.0× speedup and 87.0% o200k savings apply to this
SEMAPRAX invocation pattern. The output binds one request and one
package digest for all results. This is most useful when an agent already
has several inputs for the same export.

## Check values, failures and the linked instructions

[Upstream issue 184](https://github.com/AiLangCore/AiLang/issues/184)
describes an older numeric inventory. The current [baseline
manifest](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Stdlib-Baseline-Manifest.tsv#L8-L9) includes both
`number.aos` and `math.aos`. The latter [exports three
helpers](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/math.aos). AiLang's [evaluation rules](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/EVAL.md#L53-L59)
allow fractional division. SEMAPRAX's [integer
profile](INTEGER-NUMERIC-PROFILE-V2.md) makes widths, checked conversions
and signed remainder explicit. Only the small integer sum is compared
across languages here.

The new [numeric review](../scripts/numeric_review/README.md) runs 85
cases per SEMAPRAX lane across the interpreter, native C11 at O0 and O2,
and Core Wasm. All 340 observations agreed with the independent oracle.
Each lane returned 54 integers, 14 arithmetic failures, 13 conversion
failures and four contract failures. The tests include all 15 `std.num`
functions, the unsigned 64-bit boundary, lazy suppression and competing
failure sites. A compact 171-byte report names the first disagreement
when present. A caller can retrieve a specific witness separately.

The new [arm64 validation](../proofs/darwin-sum/README.md) connects
ordinary linked executables to a narrower claim. Lean proves the modeled
sum and depth limit. The machine checker decodes six positive-input
images and follows admitted paths under explicit call contracts. Z3
compares the linked checked-add instructions against a 65-bit signed
reference over arbitrary operand pairs. Tests reject 72 instruction
mutations. The zero case has execution evidence only.

Calling through `main` consumes one frame before the sum begins. Input
254 returns 32,385, while 255 selects depth failure. A direct scalar
export starts one frame earlier, so 255 succeeds and 256 fails. A
subsequent call on the same Wasm instance succeeds. This distinction
matters when choosing a reference for cross-backend checks.

The correspondence between the recurrence and the machine assumptions
is reviewed manually. Instruction semantics, extraction, ABI, runtime
status handling and linked library behavior remain trusted. The evidence
covers a specific program family on Darwin arm64. It cannot certify the
whole production backend.

## OPT implementation record

- [#2226](https://github.com/wavect/semaprax/issues/2226) Check recursive summation against a boundary oracle
- [#2227](https://github.com/wavect/semaprax/issues/2227) Inspect a Core Wasm artifact without running it
- [#2228](https://github.com/wavect/semaprax/issues/2228) Compare root and modular AiLang launchers on real arithmetic
- [#2229](https://github.com/wavect/semaprax/issues/2229) Generate portable integer boundary cases with an independent oracle
- [#2230](https://github.com/wavect/semaprax/issues/2230) Identify arithmetic in linked arm64 sum binaries
- [#2231](https://github.com/wavect/semaprax/issues/2231) Resolve actual Wasm ABI types and host requirements
- [#2232](https://github.com/wavect/semaprax/issues/2232) Verify checked addition decisions on linked recursive returns
- [#2233](https://github.com/wavect/semaprax/issues/2233) Build equivalent recursive sum programs with both toolchains
- [#2234](https://github.com/wavect/semaprax/issues/2234) Separate Wasm ABI breaks from changed host requirements
- [#2235](https://github.com/wavect/semaprax/issues/2235) Check numeric error precedence and lazy suppression
- [#2236](https://github.com/wavect/semaprax/issues/2236) Prove recursive sum and depth outcomes
- [#2237](https://github.com/wavect/semaprax/issues/2237) Exercise AiVM and SEMAPRAX Wasm execution directly
- [#2238](https://github.com/wavect/semaprax/issues/2238) Bound and replay Wasm surface decisions
- [#2239](https://github.com/wavect/semaprax/issues/2239) Run a common numeric corpus through all four execution paths
- [#2240](https://github.com/wavect/semaprax/issues/2240) Replay and mutate native sum evidence
- [#2241](https://github.com/wavect/semaprax/issues/2241) Measure matched fresh-process execution including startup
- [#2242](https://github.com/wavect/semaprax/issues/2242) Exercise emitted and hostile Wasm interfaces
- [#2243](https://github.com/wavect/semaprax/issues/2243) Make numeric regressions actionable with compact witnesses
- [#2244](https://github.com/wavect/semaprax/issues/2244) Measure source token cost and artifact overhead on paired computations
- [#2245](https://github.com/wavect/semaprax/issues/2245) Publish replayable numeric differential evidence
- [#2246](https://github.com/wavect/semaprax/issues/2246) Verify execution evidence offline and detect result drift
- [#2247](https://github.com/wavect/semaprax/issues/2247) Document AiLang runtime tradeoffs and executable SEMAPRAX improvements
- [#2248](https://github.com/wavect/semaprax/issues/2248) Amortize public Wasm startup across a checked argument batch
- [#2249](https://github.com/wavect/semaprax/issues/2249) Preserve exact integers and statuses in compact Wasm call replies
- [#2250](https://github.com/wavect/semaprax/issues/2250) Exercise real Wasm batches, invalid inputs and failure recovery
- [#2251](https://github.com/wavect/semaprax/issues/2251) Benchmark batched versus separate SEMAPRAX Wasm invocations
