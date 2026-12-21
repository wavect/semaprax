# Which text operations and debug traces can an agent rely on?

Status: Comparative review.

Audience: language users, compiler maintainers and developers of agent tools.

21 December 2026 · [Reproduction](../benchmarks/cross-language-v1/ailangcore/TEXT.md) · [Local observations](../benchmarks/cross-language-v1/ailangcore/text.json) · [Earlier execution study](AILANGCORE-EXECUTION-REVIEW.md)

AiLang expressed five Unicode and byte questions in fewer source tokens.
The SEMAPRAX applications produced all seven expected results, including
two lookups the sampled AiLang compiler refused. For repeated queries
we added a [compiled cursor](../examples/unicode-cursor-project/README.md)
so an agent can ask several questions about the same input without
generating new source. We also added an interpreter trace comparison
that found a changed branch even when both programs returned 42.

## Test the language contract at the point of use

We inspected [AiLangCore/AiLang](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/README.md) at
`4d7b14311bff60a00511b48781fe965795a8fd64`, the [beta.58 release](https://github.com/AiLangCore/AiLang/releases/tag/v0.0.1-beta.58)
and its bundled AiVM payloads. The [release sync](https://github.com/AiLangCore/AiLang/pull/203)
ties that version to the development work. Nine issues and no pull
requests were open at inspection. The [dynamic call change](https://github.com/AiLangCore/AiLang/pull/200)
describes lowering for a single validated candidate with a remaining
restriction on multiple candidates. The [release build change](https://github.com/AiLangCore/AiLang/pull/202)
separates slow build conditions from semantic failures. Both distinctions
matter when evaluating a toolchain.

We used four separate observations for each text task. Does the language
describe it? Does a released compiler emit an artifact? Does that exact
artifact execute on more than one host? Does the answer match independent
Unicode and byte calculations? A source validator or a successful process
exit in isolation cannot settle all four.

### One string, three different index spaces

The test input was `Aé🙂éé`. Its scalar values in hexadecimal are
`41 E9 1F642 65 301 E9`. In UTF-8 it occupies twelve bytes. The acute
accent following the standalone e is a separate scalar. The last é is
precomposed. Neither language was asked to normalize text or count
user-perceived characters.

| Zero-based question | Expected | AiLang beta.58 | SEMAPRAX |
| --- | ---: | --- | --- |
| How many scalars? | 6 | 6 | 6 |
| How many bytes? | 12 | 12 | 12 |
| What is byte 3? | 240 | 240 | 240 |
| Where is the next precomposed é from scalar 2? | 5 | 5 | 5 |
| How many bytes precede scalar 3? | 7 | 7 | 7 |
| Which code point is scalar 2? | 128578 | Build refused | 128578 |
| Which code point is at the end position, 6? | −1 | Build refused | −1 |

AiLang's [migration contract](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Deterministic-Text-Bytes-Primitives.md)
puts deterministic operations in the language and standard library.
[IL](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/IL.md#L32-L45) describes `StringScalarAt` and the
[validator](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/validate.aos#L449-L456) expects two
children. The packaged root executable returned `RUN001` with
`unsupported expr kind: StringScalarAt` for both lookups. No bytecode
was produced. The result is specific to these invocations. We exercised
primitive nodes directly to probe the lowering path. The migration guide
recommends public library functions in application code.

The other five AiBC1 programs each returned the expected integer in
the native VM, the WASI VM and the Emscripten VM. The two Wasm variants
ran under Node, using the [previous adapter](../benchmarks/cross-language-v1/ailangcore/invoke.mjs).
SEMAPRAX's interpreter, native executable and generated Wasm binding
agreed on all seven programs. We checked the Project revision, the
imported function in the graph and a formatting round trip before
executing the same probe body. These are 15 observed AiVM results and
21 SEMAPRAX results. No result was imputed for a compiler refusal.

### Make invalid offsets observable

The new [SEMAPRAX source module](../examples/unicode-cursor-project/src/cursor.spx)
reuses the bundled [UTF-8 decoder](../std/data-json-utf8/src/utf8.spx).
It accepts a borrowed byte view. It counts scalars, maps scalar and byte
offsets in both directions, reads code points and searches from a scalar
ordinal. It accepts the end boundary for position conversion and rejects
interior continuation bytes. It keeps scanning after an early answer so
an invalid suffix still returns −2. A missing value in valid input
returns −1. Raw byte count and byte lookup remain available for malformed
data. This is an importable Project module outside the bundled catalog.

The [focused verifier](../examples/unicode-cursor-project/verify.mjs)
made 1,825 differential checks with ten valid inputs, 137 malformed
suffixes and argument controls. It also checked 30 local host requests,
including malformed frames, unpaired surrogates, invalid widths and
tampered Wasm. Its reference uses code-point iteration, UTF-8 encoding
and fatal decoding. Those checks do not establish Unicode normalization
or grapheme segmentation.

## Measure the task the agent actually performs

These source counts include the full UTF-8 application entries for the
five mutually successful tasks. The SEMAPRAX probes spell out bytes and
include an export and an entry point. The AiLang programs use intrinsic
nodes with a string literal and exported start. Shared dependencies,
manifests, prompts and generated artifacts are excluded from both source
totals. All original spellings are in the [archive](../benchmarks/cross-language-v1/ailangcore/text.json).

| Five questions | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Five AiLang application sources | 896 | 268 | 273 |
| Five SEMAPRAX application sources | 1,785 | 678 | 678 |
| One SEMAPRAX query request | 73 | 30 | 32 |
| Bound reply including newline | 192 | 99 | 98 |

AiLang wins the source-size comparison on these probes. The SEMAPRAX
query rows describe a different workflow with an existing package.
The [new reader](../examples/unicode-cursor-project/README.md#ask-several-questions-with-one-text-value)
accepts a compact JSON request, verifies its shape and calls the compiled
operations on a single Wasm instance.

```json
["Aé🙂éé",["count","width",["byte",3],["find",2,233],["offset",3]]]
```

The result vector is `[6,12,240,5,7]`. The [measured reply](../benchmarks/cross-language-v1/ailangcore/query_cost.json)
also binds the exact input and loaded Wasm with two digests. The complete
exchange cost 129 o200k tokens. Building the unmodified Project once
produced 30,135 bytes of files, excluding the host and Node. The caller
must trust the local binding directory and generated JavaScript. No
equivalent AiLang query service was timed or assigned a token cost.

## Separate runtime logs from execution history

The [AiLang debug workflow](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Agent-Debug-Workflow.md)
encourages collecting evidence without editing the application. We ran
the [minimal fixture](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/examples/debug/apps/debug_minimal.aos)
with `debug trace run` through both packaged launchers in a private
directory with a restricted environment.

- The root command returned zero and produced seven files. Its diagnostic
  recorded `AIVM000` at program counter 7. A runtime log included the
  argument syscall. Reported high-water marks were 12 string arena bytes,
  zero byte arena bytes and one node.
- The configuration reported debug mode `off`. The VM trace, structured
  events and syscall arrays were empty. The runtime log still contained
  activity. A consumer should distinguish a missing observation from
  evidence that no work occurred.
- The modular launcher returned `CLI001` for the debug verb and exit 2.
  That says nothing about the runtime executing the application.
- The direct run printed an integer zero. The [scenario golden](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/examples/debug/golden/minimal.stdout.txt)
  describes a void result. The [scenario](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/examples/debug/scenarios/minimal.scenario.toml)
  specifies replay with an event file. We ran the direct trace command,
  so this mismatch cannot establish that the scenario fails.

The [sample completion manifest](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Sample-Completion-Manifest.md)
separates function, determinism, performance and memory checks.
[Sample completion](https://github.com/AiLangCore/AiLang/issues/162) and
[async fan-out](https://github.com/AiLangCore/AiLang/issues/56) remain
open topics. A single memory counter cannot diagnose a leak, and the
minimal fixture does not exercise concurrent workloads.

### Find a changed execution path when outputs still agree

The new [Project debugger](../scripts/project_debug/README.md) checks
real prepared-interpreter visits against the authenticated execution
revision, compares traced and untraced outcomes and repeats the capture.
It rejects incomplete traces. It identifies an expression inside its
own revision, then compares depth, stable function ID, phase, structural
role, operation and call target across revisions. It reports outcome
changes separately. It never uses an old trace to choose executable paths.

In the branch regression, addition of 19 and 23 and subtraction of 8
from 50 both returned 42. Event 3 changed from the then arm to the else
arm. A different regression changed the result without changing the
visited structure. Both distinctions survive the compact projection.

The calculator test recorded 60 visits and 61 fuel steps. The [summary](../scripts/project_debug/calculator.json)
took 655 bytes, compared with 30,530 bytes for the full capture. A window
around event 2 took 976 bytes. The summary retains counts and terminal
status. It omits per-event detail. The current tool covers the documented
scalar interpreter subset. It does not attach to machine code, reconstruct
each intermediate value or grant authority to call external services.

## Check widened values and two distinct overflow sites

The [scalar batch host](../scripts/target_review/SCALAR_BATCH.md) now
supports all seven types in the public Wasm scalar binding. It validates
every row before calling the binding. Signed 64-bit integers remain
decimal strings. Small integers and Unicode scalars have exact bounds.
Float words travel as fixed-width hexadecimal strings preserving signed
zero, subnormals and infinity. NaNs have one canonical representation
per width because payloads can change between JavaScript and Wasm.

The [widened-host rerun](../benchmarks/cross-language-v1/ailangcore/scalar_wide.json)
used the same twelve inputs as the [earlier run](../benchmarks/cross-language-v1/ailangcore/scalar_cost.json).
Median elapsed time was 60.39 ms in one batch and 729.66 ms across
separate processes. The combined o200k counts remained 173 and 1,329.
These local measurements cover startup and the calls together.

[AiLang subAbs](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/math.aos#L43-L54) subtracts before
taking the absolute value. The [SEMAPRAX experiment](../proofs/darwin-distance/README.md)
preserves that ordering with checked signed 64-bit operands. Subtraction
outside the signed range selects arithmetic code 2. A representable
difference equal to the minimum signed integer selects code 8 at negation.
At initial depth zero, 49 boundary pairs yielded 33 values, 13 subtraction
failures and three negation failures. The interpreter, linked probe and
independent reference agreed.

Three Lean theorems characterize the source model. Z3 checked five
disjoint paths through a 548-byte linked Darwin arm64 function over all
signed input pairs and unsigned 32-bit initial depths under the stated
assumptions. Tests changed 107 instruction and data bits individually.
A private C entry exposes the production-generated helper for testing.
The proof trusts extraction, instruction semantics, memory and ABI
conditions, specified runtime calls and the manually reviewed connection
between the models. It does not establish production-wide compiler
correctness.

## OPT implementation record

- [#2252](https://github.com/wavect/semaprax/issues/2252) Count Unicode scalars in validated UTF-8 views
- [#2253](https://github.com/wavect/semaprax/issues/2253) Check absolute differences at signed boundaries
- [#2254](https://github.com/wavect/semaprax/issues/2254) Translate scalar and byte positions at exact UTF-8 boundaries
- [#2255](https://github.com/wavect/semaprax/issues/2255) Capture verified source events from a real project run
- [#2256](https://github.com/wavect/semaprax/issues/2256) Bind a linked two-argument Darwin arithmetic helper to source
- [#2257](https://github.com/wavect/semaprax/issues/2257) Accept the full integer and Unicode scalar lanes in Wasm batches
- [#2258](https://github.com/wavect/semaprax/issues/2258) Find and inspect code points by scalar ordinal
- [#2259](https://github.com/wavect/semaprax/issues/2259) Verify which debug artifacts the pinned SDK produces
- [#2260](https://github.com/wavect/semaprax/issues/2260) Summarize repeated execution visits and status per function
- [#2261](https://github.com/wavect/semaprax/issues/2261) Prove signed subtraction, negation and outcome selection on linked words
- [#2262](https://github.com/wavect/semaprax/issues/2262) Round-trip floating-point Wasm batches without JSON coercion
- [#2263](https://github.com/wavect/semaprax/issues/2263) Check UTF-8 cursor operations against independent reference data
- [#2264](https://github.com/wavect/semaprax/issues/2264) Exercise multibyte string and byte operations on the pinned SDK
- [#2265](https://github.com/wavect/semaprax/issues/2265) Focus on a bounded execution window around one event
- [#2266](https://github.com/wavect/semaprax/issues/2266) Mechanize a source model for the absolute difference
- [#2267](https://github.com/wavect/semaprax/issues/2267) Rebuild and challenge the absolute difference evidence
- [#2268](https://github.com/wavect/semaprax/issues/2268) Exercise mixed signatures, refusals and replay across all public scalar types
- [#2269](https://github.com/wavect/semaprax/issues/2269) Recheck exact-integer batch efficiency after widening
- [#2270](https://github.com/wavect/semaprax/issues/2270) Ship an executable import example and concise cursor guide
- [#2271](https://github.com/wavect/semaprax/issues/2271) Compare Unicode and byte results across SEMAPRAX execution routes
- [#2272](https://github.com/wavect/semaprax/issues/2272) Find the first observed control-flow difference across two projects
- [#2273](https://github.com/wavect/semaprax/issues/2273) Measure matched text programs and cross-runtime consistency
- [#2274](https://github.com/wavect/semaprax/issues/2274) Replay a debugging session from explicit inputs
- [#2275](https://github.com/wavect/semaprax/issues/2275) Make the text and debug study replayable offline
- [#2276](https://github.com/wavect/semaprax/issues/2276) Exercise real multi-module branch changes and interpreter failures
- [#2277](https://github.com/wavect/semaprax/issues/2277) Review AiLang debugging, text and arithmetic maturity with reproducible results
- [#2278](https://github.com/wavect/semaprax/issues/2278) Expose raw byte width and indexing next to Unicode cursor exports
- [#2279](https://github.com/wavect/semaprax/issues/2279) Query a UTF-8 string once through the compiled cursor package
- [#2280](https://github.com/wavect/semaprax/issues/2280) Measure and test compact text requests without hiding setup costs
