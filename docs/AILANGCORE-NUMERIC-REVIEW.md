# What happens to −7 divided by 2?

Status: Comparative review.

Audience: language users, compiler maintainers and developers of agent tools.

21 December 2026 · [Reproduction](../benchmarks/cross-language-v1/ailangcore/NUMBERS.md) · [Local observations](../benchmarks/cross-language-v1/ailangcore/numbers.json) · [Previous text study](AILANGCORE-TEXT-REVIEW.md)

An agent translating an AiLang calculation to SEMAPRAX needs to know
whether the caller wants a fractional number, a quotient or a rounded
integer. On the released SDK, doubling the result of `floor(−7 / 2)`
gave −7. SEMAPRAX integer division returns −3, and its new exact ratio
floor returns −4. Replacing the function by name alone would change
the result.

## Check the issue against the release

We revisited [AiLangCore/AiLang](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/README.md) at
`4d7b14311bff60a00511b48781fe965795a8fd64` and the [beta.58 SDK](https://github.com/AiLangCore/AiLang/releases/tag/v0.0.1-beta.58).
The nine open issues included [numeric completeness](https://github.com/AiLangCore/AiLang/issues/184),
[Wasm delivery](https://github.com/AiLangCore/AiLang/issues/10) and
[native compilation](https://github.com/AiLangCore/AiLang/issues/11).
There were no open pull requests at inspection. The earlier studies cover
[diagnostics, package boundaries and project handoff](AILANGCORE-REVIEW.md),
[deployed execution and host imports](AILANGCORE-EXECUTION-REVIEW.md)
and [Unicode and debugging](AILANGCORE-TEXT-REVIEW.md).

The numeric issue describes an older inventory. The current [baseline](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Stdlib-Baseline-Manifest.tsv)
lists 38 functions in [number](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/number.aos) and three in
[math](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/math.aos). We matched each list in order to exported
names and function definitions. Both files and their str and core
dependencies matched the release bytes. That resolves the inventory
question. Observable behavior requires a second check.

The [library grid](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Stdlib-TLDR-Grid.md) describes an
integer-first design, while the [evaluation rules](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/EVAL.md#L53-L59)
and [IL](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/IL.md#L28-L30) allow fractional division.
The arithmetic [source](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/number.aos#L555-L628) delegates
division and remainder to primitives. The four rounding wrappers return
their argument unchanged. A whole-number test can pass for every one
of those wrappers without distinguishing their meanings.

## Use a witness inside the program

We built 29 numeric programs and ran each artifact in the native AiVM
and the WASI and Emscripten VMs under Node. The 87 observations include
intentional failures. On all three hosts the four direct nonintegral
division cases exited successfully with empty stdout. Empty output
cannot tell us which numeric value was computed. For each sign pair we
built a second program multiplying the quotient by its divisor. Those
returned the original dividend. This distinguishes fractional behavior
from integer truncation on these inputs without depending on how the
host prints fractions.

We then imported the actual release library, divided ±7 by 2, called
each rounding function and doubled its result. An integral result would
have doubled to an even integer. Every result was odd.

| Operation | AiLang doubled result at −7/2 | SEMAPRAX ratio result at −7/2 | SEMAPRAX ratio result at 7/2 |
| --- | ---: | ---: | ---: |
| Floor | −7 | −4 | 3 |
| Ceiling | −7 | −3 | 4 |
| Truncation | −7 | −3 | 3 |
| Round, with ties to even specified on SEMAPRAX | −7 | −4 | 4 |

The positive AiLang probes all returned 7 after doubling. The table
compares different contracts. The experiment establishes the behavior
of these calls without assuming an upstream tie policy. SEMAPRAX ratios
remain two signed integers until an explicit rounding decision. They
do not provide a general fractional arithmetic type.

Both systems returned the same signed remainders for the five nonzero
divisors tested. Both failed on zero for division and remainder. AiVM
reported `AIVM007` with operation details. The SEMAPRAX interpreter
and Wasm distinguished status 4 from 6 and overflow 5 from 7.
The tested native CLI returned exit 71 with an operation-specific
diagnostic. It did not expose the cause as a separate code. We exercised
minimum divided by −1 and minimum modulo −1 only on SEMAPRAX.

## Choose a rounding rule without losing a bit

The [new module](../examples/ratio-rounding-project/src/rounding.spx)
computes a truncating quotient and signed remainder. For nearest-even it
compares the distance to the current integer with the distance to the
adjacent integer using nonpositive magnitudes. This avoids negating
the minimum signed integer and doubling a large remainder. An exact tie
moves only when the current quotient is odd. Signs come from the original
operands, which matters when the quotient is zero.

The [rational oracle](../examples/ratio-rounding-project/verify.py)
checked 91 ratios on both interpreter and native and 8,493 on Wasm
across all four modes. Each route also rejected eight invalid calls.
These functions use preconditions for zero divisors and unrepresentable
quotients. The separate raw operator probes exercise arithmetic failure
codes directly.

## Preserve valid negative input and explain fallback

AiLang's [signed parser](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/number.aos#L772-L895) returned
−1 for `"-1"` and 7 for `"007"`. It returned the supplied fallback
999 for `"+1"`, `"-"` and `"7x"`. The [SEMAPRAX reader](../examples/signed-decimal-project/README.md)
accepts an optional plus or minus and ASCII digits. If exact compatibility
with these AiLang inputs matters, reject an initial plus before parsing.

Callers can request a status separately from the fallback value. This
distinguishes a valid −1 from an invalid input with fallback −1. The
parser accumulates a nonpositive integer so the last digit of the signed
minimum fits. It stops arithmetic on range failure but continues checking
the remaining bytes for syntax errors. Interpreter and native shared
48 cases with Wasm. Wasm also covered every possible second byte after
the digit 1 and three inputs of 65,536 bytes.

## Count complete application entries and disclose the common code

The [literal example](../examples/unicode-cursor-project/README.md#use-a-literal-in-a-project-entry)
passes a borrowed UTF-8 literal to reusable source functions. The compiler
checks a complete entry with a stable ID and explicit imports. The old
version constructed a byte array and supplied a separate public adapter.
The new one uses an internal Project entry. Use the existing adapter
when a public data binding is required.

The five shared tasks count scalars, measure bytes, read a byte, find
the next é and convert a scalar offset to a byte offset. They returned
6, 12, 240, 5 and 7 respectively. We reran each AiLang layout on three VM
hosts and each new SEMAPRAX entry on interpreter, native and private Core
Wasm. The two scalar reads refused by AiLang in the prior study remain
outside this common set. The earlier request and reply are excluded.

| Five full entry files, counted separately | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Previous SEMAPRAX entries | 1,785 | 678 | 678 |
| AiLang in the previous layout | 896 | 268 | 273 |
| AiLang with indentation collapsed | 796 | 238 | 243 |
| New canonical SEMAPRAX entries | 618 | 206 | 211 |

The new entries use 69.6% fewer o200k tokens than the former SEMAPRAX
entries and 13.4% fewer than the single-line AiLang entries. That average
hides one exception. Scalar count took 41 tokens on SEMAPRAX and 40 on
single-line AiLang. This comparison measures those concrete spellings.
It does not establish optimal source size for either language.

The SEMAPRAX setup adds 4,104 bytes or 1,232 o200k tokens for the cursor,
text helpers, manifest and tests. Counting that setup once gives 1,438
tokens for a fresh five-entry task. The SDK primitives require no
corresponding user module. With this mix, a 32-token advantage per
five entries offsets the setup at 39 repetitions if an agent must supply
all four files once. Both source comparisons exclude toolchains, bundled
libraries, generated artifacts and test drivers. Repository users can
reuse the checked-in setup directly.

For the six numeric applications returning the same integer in both
languages, one exact division and five remainder cases, complete
SEMAPRAX entries took 150 o200k tokens against 264 for AiLang.
This excludes the four nonintegral divisions and the two zero-divisor
failures. Source counts alone say nothing about runtime performance.

## Follow division through the linked function

[The native study](../proofs/darwin-division/README.md) binds the checked
division graph to production-generated C and a selected 444-byte linked
Darwin arm64 wrapper. It tests 121 input pairs and 12 extra depth cases.
Two Lean theorems characterize successful truncation and the order of
failures. Z3 covers five paths through return over both 64-bit operands
and all unsigned 32-bit entry depths. The paths cover the 99 reachable
instruction addresses before the invariant-failure blocks.

The private wrapper exposes a generated function to the test harness.
The result assumes the documented decoder, ABI, memory separation,
status machinery, available arena space and runtime contracts. The model
and linked-code extraction are trusted. A proof for this one wrapper
cannot establish correctness of the compiler, the runtime bodies or the
new rounding and parsing modules.

## OPT implementation record

- [#2281](https://github.com/wavect/semaprax/issues/2281) Round signed i64 ratios toward either infinity
- [#2282](https://github.com/wavect/semaprax/issues/2282) Parse signed decimal byte views including i64 minimum
- [#2283](https://github.com/wavect/semaprax/issues/2283) Reconcile AiLang numeric exports with the released SDK
- [#2284](https://github.com/wavect/semaprax/issues/2284) Check linked arm64 signed division against a source model
- [#2285](https://github.com/wavect/semaprax/issues/2285) Reduce repeated source for compiled UTF-8 questions
- [#2286](https://github.com/wavect/semaprax/issues/2286) Round exact i64 halves to even without overflow
- [#2287](https://github.com/wavect/semaprax/issues/2287) Distinguish malformed decimal input from range errors
- [#2288](https://github.com/wavect/semaprax/issues/2288) Check ratio rounding across interpreter, native and Wasm
- [#2289](https://github.com/wavect/semaprax/issues/2289) Validate linked quotient and division failure paths symbolically
- [#2290](https://github.com/wavect/semaprax/issues/2290) Test decimal ingestion across execution targets
- [#2291](https://github.com/wavect/semaprax/issues/2291) Reject drift in linked division validation
- [#2292](https://github.com/wavect/semaprax/issues/2292) Recheck Unicode source cost on equivalent entry points
- [#2293](https://github.com/wavect/semaprax/issues/2293) Exercise division, modulo and rounding in released AiLang
- [#2294](https://github.com/wavect/semaprax/issues/2294) Measure signed division across SEMAPRAX execution routes
- [#2295](https://github.com/wavect/semaprax/issues/2295) Test numeric study replay and report agent costs
