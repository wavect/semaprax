# Reproducible property witnesses

Status: API and example guide.

Audience: developers reproducing property test failures.

Use `semaprax::properties::reduce_counterexample` or the read-only example for
one explicit function ID. The [bulk generator](PROPERTY-TESTS-V1.md) retains
its original wire, limits and nonclaims. The witness is a separate opt-in
analysis. It never runs a target or writes the source.

```sh
file=benchmarks/cross-language-v1/kodo/property_comparison/broken.spx
cargo run --locked -p semaprax --example property_witness -- "$file" probe.identity --seed 42 --max-cases 16 --max-probes 256 > witness.json
cargo run --locked -p semaprax --example property_witness -- "$file" probe.identity --seed 42 --max-cases 16 --max-probes 256 --verify witness.json
```

In this example the ninth case returns `9223372036854775806` for
`9223372036854775807`. Reduction finds `identity(101) = 100`. The valid
control in the same directory produces `no_counterexample_observed`.

## Search and reduction

The property analyzer checks the live source and uses the selected function's
original declaration index, parameter names, scalar lattice and seeded streams.
Only the selected function spends the analyzer's one million steps. Rejected
preconditions and runtime failures do not count as false postconditions.
Unsupported shapes or exhaustion before a witness produce `deferred` with
a reason. A completed search with no witness reports the number of cases
attempted, including filtered and trapping cases. This outcome includes
`passed`, `filtered` and `runtime` counts and the number of `ensures` clauses. This cannot prove correctness
or even the existence of an admissible input.

For a single [optional or flat record input](PROPERTY-TESTS-V1.md#optional-inputs),
ordinary witness search uses the bulk cases. Guided search uses those cases
except for its finite bool/optional-bool product described in
[guided search](PROPERTY-GUIDED-V1.md). Both retain the original value during reduction. Replay with the source,
ID, seed and limits that produced the receipt. The record spelling
describes the input and is outside the scalar `interpret --arg` interface.

For the first false postcondition, retain both its zero-based `case_index` and
the first false `ensures_index`. Visit parameters once in declaration order.
For i64, i32 and u8, try subtracting each power of two from the current magnitude
in descending order, starting at 2^63. Skip amounts larger than the magnitude.
Preserve the sign until zero. Try false for true. Leave char and floating-point
inputs unchanged. Each probe must satisfy every guard, complete the body, and
first fail the same clause. Only then replace the tuple and result. This greedy
pass can miss smaller witnesses, especially for interacting inputs.

For a text, `Vec<i64>`, `Vec<bool>` or borrowed `Vec<string>`, first try the empty value,
then remove ever shorter runs of characters or elements. Try `a` for each
remaining character of a text, zero or a smaller magnitude for each integer,
`false` for each `true`, or the empty string for each nonempty element of a text list. List elements
remain in their original order. With such a parameter the whole
pass repeats until nothing changes. No single character or element of a result
with `pass_complete` can then be removed.

Defaults are the v1 seed, 64 cases and 256 probes. The limits are 1–4096 cases,
0–4096 probes and 64 parameters. Zero probes retains the original failure.
`stop` records `pass_complete`, `probe_budget`, `step_budget` or `unsupported`.
`probes` counts attempted alternatives and `accepted` counts retained changes.
Generation and reduction share fuel.

## Receipt and replay

`semaprax.property-witness.v1` contains `authority` set to `none`, the checked
revision, stable ID, decimal string seed, case and probe limits, steps and
`observation`. The `source_sha256` field uses the bulk source digest domain
`semaprax.property-tests.source.v1`, one NUL byte, little-endian u64 length
and exact UTF-8 bytes. Both `original` and `reduced` use v1 scalar spellings
for ordered name/value arguments and result. The API returns compact JSON.
The example appends one LF and limits the line to 65,536 bytes.

Verification treats a bounded regular receipt file as opaque bytes. The caller
must supply the source, ID and options independently. Exit 0 prints a freshly
computed report, including on an observed failure or deferral. Exit 1 indicates
a byte mismatch and 2 an input or analysis error. Inspect `observation.outcome`
to distinguish results. A matching receipt authenticates neither the author
nor any execution authority. Source checks detect persistent drift between
reads and cannot exclude a transient edit restored before the final read.

## Strict automation

Add `--strict` to the example for a CI decision. The report stays byte-identical.
The default mode still returns zero for any completed analysis. In strict mode
a counterexample returns 3. A deferral, missing postconditions, any runtime
failure in a completed search, or a wholly filtered search returns 4. A search
with at least one tested postcondition, zero runtime failures and no false
clause returns 0. Other filtered inputs are permitted. Probe failures during
reduction do not supersede an observed counterexample. An exact replay still
evaluates this policy and stale evidence still takes precedence with exit 1.

## Brief display

Add `--brief` for compact JSON with `id` and `status`. A completed search
reports `passed`, `filtered` and `runtime`, with status `sampled`,
`inconclusive` or `no_postcondition`. A function without clauses has zero
tested postconditions. A counterexample includes the zero-based `clause`
and `reduced` tuple. A deferral includes its reason.
`--brief --strict --verify witness.json` compares the complete live receipt,
decides strict status, then renders this view. A brief response itself will
fail verification. Keep the default output for later replay.

Focused regression coverage lives in `tests/property_tests_v1.rs`. The
[paired fixtures](../benchmarks/cross-language-v1/kodo/property_comparison/)
also exercise fresh replay.

## Nested call postconditions

Witness evaluation checks an admitted callee's postconditions after its body
and before returning its value. A false callee postcondition is a runtime
failure of the sampled call. Only a false clause on the selected function
counts as its counterexample. Reduction rejects nested failures. The original bulk
property-test v1 report keeps its documented behavior and bytes.

When search encounters at least one such failure, the observation includes
`first_callee_failure` with the callee's stable ID, zero-based
`ensures_index` and zero-based `case_index`. It records the first failure
encountered during the original search. Later search cases and reduction
probes do not replace it. The field is absent if none was observed. It does
not include source text, imply a complete execution trace, or authorize a
change. Step and call-depth limits still apply to callee contracts.

## JUnit export

Use `--junit` for one XML 1.0 suite with one test case per invocation.
For the broken example above, the following command writes a failure and
exits 3 after confirming the original full JSON receipt.

```sh
cargo run --locked -p semaprax --example property_witness -- "$file" probe.identity --seed 42 --max-cases 16 --max-probes 256 --verify witness.json --junit > result.xml
```

| Exit | Element inside `testcase` | Meaning |
| --- | --- | --- |
| 0 | `system-out` | Sampled with tested clauses and no observed failure |
| 3 | `failure` | A counterexample with clause and original and reduced tuples |
| 4 | `error` | Inconclusive, including no coverage, no clause, runtime failure or deferral without a counterexample |

Strict exits apply automatically. The suite properties identify the checked
input and search, and the element text contains the observation as escaped
JSON. A green case reports sampled coverage only. Keep the full JSON for
`--verify`. XML and brief JSON cannot serve as receipts. Combining `--brief`
and `--junit`, unrepresentable XML, output above 65,536 bytes or failed
replay yields an error without a suite. A consumer must check the process
exit even when there is no report.

## Opt-in targeted witnesses

The example accepts `--range NAME=MIN..MAX` for one named `i64` parameter.
Both endpoints are inclusive. It tries the minimum and maximum first and then
seeded values within the interval; other parameters use the ordinary scalar
stream. This is a bounded sampler, not a proof of range coverage. Bounds use
signed decimal integers, including the full i64 range.

`--product` enumerates bool parameters (`false`, then `true`) and named i64
ranges in descending order, with the rightmost parameter changing fastest.
Provide a range for every i64 parameter; each range contains at most 256
values. Other types and a product whose size exceeds u64 are refused. At most
`--max-cases` tuples are attempted. The receipt reports the total as a decimal
string, attempts and whether enumeration stopped before the complete product,
including when a counterexample or evaluation refusal ends it early.

`--coupled` additionally tries moving pairs of equal i64 arguments towards zero
together. Every candidate respects the supplied ranges, retains the same
first false selected clause, and shares the normal probe and evaluation
budgets. Runtime failures and filtered candidates cannot become reductions.
Coupled shrinking is available with either targeted mode.

These flags produce the distinct `semaprax.property-witness-targeted.v1`
receipt, binding the source, seed, mode, ranges, budgets and coupled option.
Exact `--verify` regenerates it from the supplied arguments. The receipt never
controls the search. Only the complete matching bytes, including the final LF,
can pass replay. The targeted `--brief` and `--junit` views add `mode`,
`ranges`, `coupled`, `attempted`, `total`, `truncated` and `receipt_sha256`.
The digest covers those original full receipt bytes. XML properties encode
ranges as escaped compact JSON. Range mode carries null total and truncation.
A truncated product without a counterexample is inconclusive even when
every attempted case passed. Strict mode and JUnit return 4 in that case.
A counterexample takes precedence over truncation and returns 3. As in
ordinary mode, request `--strict` with `--brief` to select strict exits.

```sh
property_witness "$file" probe.identity --range x=1..3 --product --max-cases 2 > witness.json
property_witness "$file" probe.identity --range x=1..3 --product --max-cases 2 --verify witness.json --brief --strict
property_witness "$file" probe.identity --range x=1..3 --product --max-cases 2 --verify witness.json --junit
```

The original witness API, sampling stream and receipt remain unchanged.

## Replay against a candidate

The external [regression tool](../scripts/graph_review/REGRESSION.md)
regenerates one full failing witness before replaying its reduced arguments
through the checked interpreter. It can compare a separate candidate with
the same contract and predicate implementations.
