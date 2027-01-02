# Property-Test Generation v1

Status: versioned bounded reference; the completion matrix owns product status.

Audience: agent and tool authors, plus compiler contributors.

`semaprax properties <file.spx>` derives bounded inputs from admitted function
signatures and evaluates their authored `requires` and `ensures` contracts.
This deterministic read-only analysis is the first executable part of the
"Property tests generated from types and contracts" roadmap item. It runs no
target or generated backend and changes no source.

## Command

```sh
semaprax properties <file> [--max-cases N] [--max-functions N] [--max-bytes N] [--seed N] [--case-timeout-ms N] [--strict] [--brief]
```

- `--case-timeout-ms`: a [wall-time limit](TEST-CASE-TIMEOUT-V1.md) for each
  function or `--instance`. Exceeding it fails the run without `--strict` too.
- `--max-cases` (default 64, maximum 4096): candidate input tuples generated
  per analyzed function.
- `--max-functions` (default 64, maximum 1024): functions processed in
  authored order before `function_budget` truncation.
- `--max-bytes` (default 64 KiB, bounds follow the Agent Context byte limits):
  whole-report output budget; overflow selects the longest fitting prefix and
  reports `byte_budget`.
- `--seed` (default 11400714819323198485 = `0x9e3779b97f4a7c15`): decimal seed
  for the deterministic per-parameter sampling streams.
- `--brief`: print the deterministic bulk `semaprax.properties-brief.v1`
  projection described below. Supplying `--brief` more than once is a usage
  error and exits 2.
- `--strict`: after the report is printed, exit with status 1 for any observed
  counterexample or any report truncation. It also fails when a function with
  `ensures` has every sampled case filtered and has neither a passing boundary
  probe nor a counterexample. These conditions do not establish that the
  declared domain is empty. Strict mode also fails when a function is
  `deferred`, a case ended with `call_depth_exceeded`, or a sampled input
  that meets `requires` stopped the function at a division by zero or an
  index outside its list (`division_by_zero`, `remainder_by_zero`, a reason
  with `index` or `bounds`): that input is a witness of an operation that
  nothing guards. Without such an input nothing is claimed. An integer
  overflow (`arithmetic_overflow`, `negation_overflow`) is counted in
  `runtime_reasons` and does not by itself fail `--strict`: every `a + b`
  without bounds has one. Standard error names strict failures. Without
  `--strict`, the command prints the same report and exits 0 for any report.
  This command's strict conditions are distinct from the guided route's
  [strict decision](PROPERTY-GUIDED-V1.md). Sampling alone cannot prove a contract.

## Sample a generic function

Select one or more concrete instances by persistent template ID. A caller in
the original module is optional. For example, save this module as `pick.spx`.

```text
module example.pick;

@id("example.pick.first")
fn first<T, U>(a: T, b: U) -> T
    ensures result == a
{
    a
}

@id("example.pick.main")
fn main() -> i64 { 0 }
```

Run the following commands with a fresh receipt path. Repeat the same
selections in the same order when verifying a receipt.

```sh
set -- properties pick.spx --instance example.pick.first i64,bool --instance example.pick.first bool,i64 --max-cases 16 --seed 7
semaprax "$@" --strict > "$TMPDIR/pick.json"
semaprax "$@" --strict --verify "$TMPDIR/pick.json"
```

Each `--instance` takes one explicit template ID and one comma-separated
list of types without spaces. Use 1 to 16 distinct selections, each with
the template's exact arity. The function must be pure with by-value
scalar arguments and scalar result. Supported type arguments are `i64`,
`i32`, `u8`, `usize`, `char`, `f32`, `f64` and `bool`. The interpreter
must admit the selected instance and its callees. The ordinary bulk
command still reports the generic template as deferred.

The compiler checks the original file and a private copy with explicit
calls appended. It checks each call's resolved template, argument types
and instance identity, then sends generated values to the checked
interpreter. Nested calls follow their own resolved substitutions.
Nothing is written to the source file.

The `semaprax.property-instances.v1` report lists each template, instance
key and type vector in request order. Read `attempted`, `passed` and
`filtered` for coverage. A failed row records its first failing case,
ordered argument values and phase. A postcondition failure includes the
zero-based clause index and result. An instance with no postcondition,
no passing samples and no failure, or exhausted evaluation limits yields
`incomplete`. Failure takes precedence over incomplete coverage.

Each selection gets up to `--max-cases` samples (default 64, maximum
4,096) and up to 64 parameters. The boundary lattice starts at the
parameter index modulo its length. Subsequent draws use the supplied
seed and parameter index independently of request order. All selections
share a million interpreter steps, with at most 20,000 per case.
A passing report covers the samples alone.

Use `--strict` to exit 1 after reporting any failed or incomplete
selection. Replay compares the entire regenerated report including the
final newline, source digest and options. A mismatch exits 1 with no
report. Invalid requests, unreadable receipts and reports over 64 KiB
exit 2. The [focused regression](../scripts/test-property-instances.py)
takes absolute `SPX` and `TMPDIR` environment variables.

## Scripted filesystem properties

Use this opt-in profile when a generated input decides whether to perform
file operations. It runs one explicitly identified function in a checked
single-file program on the interpreter. The ordinary bulk profile continues
to defer functions with effects.

```sh
semaprax properties demo.spx --fixtures request.json --strict > report.json
semaprax properties demo.spx --fixtures request.json --verify report.json
```

For example, the [executable fixture](../scripts/test-property-fixtures.py)
calls `demo.run` with both Boolean values. One path skips file access.
The other creates `out` with byte 65 and reads it back.

```json
{
  "schema": "semaprax.property-fixtures.v1",
  "function": "demo.run",
  "seed": 42,
  "cases": 8,
  "max_steps": 20000,
  "script": [
    {"op": "write", "path": "out", "bytes": [65]},
    {"op": "read", "path": "out", "bytes": [65]}
  ]
}
```

The function takes one by-value `i64` or `bool`, returns `bool`, and declares
`fs.read`, `fs.write` or both. The file must fit the hosted filesystem v1
interpreter profile. A generic function, a different effect or a file with
`decreases` clauses is unsupported. Native C and Wasm do not run this profile.

Each sample, reduction candidate and confirming replay starts at the beginning
of the script with fresh in-memory state. A run can consume any prefix,
including zero steps. A read receives the given bytes. A create-new write
must match the path and bytes exactly. Later reads must agree with it.
A different operation or answer reports `unexpected_operation`. An operation
after the last step reports `script_exhausted`. Neither can pass. The
script grants no access to the machine's files. Reports include the complete
request, so keep secrets out of the input.

A request is at most 64 KiB, with up to 32 ordered operations, 256 bytes per
relative path, 16 KiB per answer and 32 KiB of answers in total. Unknown
or repeated fields are invalid. The seed is an unsigned 64-bit integer.
Choose 1 to 64 samples and 1 to 1,000,000 interpreter steps per attempt.
The precondition check and the function share that allowance. Sampling and
up to 256 reduction probes share one million steps. A final confirmation
has its own per-attempt limit. Wall-clock timeouts are unavailable here.

The `semaprax.property-fixtures-report.v1` receipt records the original
source and request digests, revision, inputs, limits, outcomes and observed
operations. A false result or execution failure starts reduction. Each
successful reduction preserves the failure kind and status. A local minimum
is relative to the tested simplifications. Inspect `failure.reduction` for
a budget stop and `failure.replay` for the confirmed input. An exhausted
step budget or an entirely filtered sample is incomplete. Passing samples
establish only the observed cases.

`--verify` regenerates the report from source and request and compares every
byte, including the final newline. It never interprets report contents as
instructions. A mismatch exits 1 with no report. `--strict` exits 1 after
printing any non-passing report. Invalid inputs and reports over 1 MiB exit 2.
Run the focused regression with absolute `SPX` and `TMPDIR` environment
variables and `python3 -B scripts/test-property-fixtures.py`.

## Admission and evaluation model

The bulk command admits a function only when it is monomorphic, declares no effects, has
only by-value direct parameters over the admitted Copy-scalar types
(`i64`, `i32`, `u8`, `char`, `f32`, `f64`, `bool`), or `usize`, `string`,
`borrow str`, `Vec<i64>` or `borrow Vec<string>` parameters, and returns one
of these types except `str` and `Vec<string>` ([Text and lists](#text-and-lists)).
Checked callers also support [carrier results](#match--variants-result-and-option)
and [optional inputs](#optional-inputs). Every other function is reported
as `deferred` with one closed reason:
`generic_function`, `declared_effects`, `unsupported_parameter_mode`,
`unsupported_parameter_type`, `unsupported_result_type`, or the first
unsupported construct found by the pre-case scan (`record_construction`,
`variant_construction`,
`record_update`,
`record_projection`, `match_expression`, `try_expression`, `generic_call`,
`unresolved_call`, `unresolved_variable`, `unsupported_callee`,
`ill_typed_expression`), `property_helper_defined`
([below](#match--variants-result-and-option)) or `evaluation_step_budget_exhausted`.

For each admitted function the generator produces deterministic candidates:
the first cases use a fixed boundary lattice per parameter (`0`, `±1`, `±2`,
`±3`, `i64::MIN`/`MAX`/`MIN+1`/`MAX-1` for `i64`; the same shape for `i32`;
`0`, `1`, `2`, `3`, `255`, `254`, `253` for `u8`; printable ASCII anchors, the
named escapes, and `\u{10ffff}` for `char`; finite literals
`0.0`, `±1.0`, `±2.0`, `±3.0`, `f32::MIN`, `f32::MAX`, `±0.5` for `f32` and
the analogous `f64` set; `true`, `false` for `bool`),
and later cases draw full-range samples from independent splitmix64 streams
seeded by mixing `(base seed, authored function index,
parameter position)`. A sampled `char` is the scalar at the drawn index of the
1,112,064 Unicode scalars in ascending order, so every scalar from `\u{0}`
through `\u{10ffff}` has one index and no surrogate has any. The index is a
64-bit draw modulo that count, which is near uniform and not exactly uniform,
and 53 drawn characters of a default run reach few of them. Sampled floats are constructed from exact 24-bit
(`f32`) and 53-bit (`f64`) magnitudes scaled by a power of two, so every
generated float is finite by construction.

Each candidate tuple is classified exactly once:

1. `requires` clauses are evaluated left-to-right under the parameter
   bindings. The first `false` clause *filters* the case — the input lies
   outside the declared domain and is not a counterexample.
2. The body is evaluated with checked arithmetic over all admitted integer
   widths, IEEE-754 float arithmetic, short-circuit booleans, lexical `let`
   (including `let mut`) bindings, plain assignment statements, bounded
   `while` loops, `if/else`, and interprocedural calls to other admitted
   local functions. Callee preconditions are re-checked at each call;
   violations surface as the `callee_requires_violated` runtime reason. A
   callee's postconditions are not evaluated. Runtime reasons are closed:
   `arithmetic_overflow`, `division_by_zero`, `remainder_by_zero`,
   `negation_overflow`, `call_depth_exceeded`, `callee_requires_violated`, and
   `loop_invariant_violated` for a false loop `invariant` of the function or
   one that it calls; `--strict` fails on the last.
   Width-specific overflow statuses collapse into `arithmetic_overflow`.
   Floats never select a runtime failure: division by zero yields an
   infinity, exactly like the interpreter engine. Every loop iteration
   charges steps, so a non-terminating loop fails closed through the shared
   step-budget path instead of hanging; field-assignment targets stay closed
   with the aggregate reasons above.
3. With the result bound, every `ensures` clause is evaluated. The first
   `false` clause is recorded as the counterexample (clause index, canonical
   clause text, full argument tuple, observed result) and stops further cases
   for that function. All-passing tuples count as discharged.

Evaluation shares one invocation-wide step budget; exhaustion stops the run
and reports `step_budget` truncation for unprocessed functions. A passing
boundary probe shows that at least one input met the preconditions.

### `match`, `?`, variants, `Result` and `Option`

A function whose body or contracts hold a `match`, a `?` or a variant
construction is evaluated by the reference interpreter, as a function over
[text and lists](#text-and-lists) is. It is deferred with `match_expression`,
`try_expression` or `variant_construction` only when `interpret` refuses it
too.

A function that returns `Result<T, E>` or `Option<T>` is called from one
generated function, `semaprax.property.case`, which has the same parameters
and `requires` clauses and discards the result. The first false `ensures`
clause of the function is its counterexample, with the rendered result. Its
signature shows the result type as written, for example `Result<i64, i64>`.
The result of a counterexample is the case and its payload, `Ok(3)`,
`Err("no")`, `Some(1)` or `None`. The function stays deferred with
`unsupported_result_type` when a parameter is not a generated type or is
`own`, or when `interpret` refuses the call. It is deferred with
`property_helper_defined` when the file itself declares a function named
`semaprax_property_case` or the identity `semaprax.property.case`; `--strict`
then says which name to change.

### Optional inputs

A pure monomorphic function with a primitive Copy scalar result can take one
`Option<i64>`, `Option<bool>` or `Option<string>`, or one non-generic record
whose leaves are those types or `i64`, `bool` or `string`. Nested records and
scalar tuple records are admitted within four record levels, sixteen total
record/leaf nodes and eight leaves. Inputs containing text use `own`; pass
other inputs by value. A false original precondition filters the case.
One such aggregate may be combined with up to seven ordinary Copy scalar
parameters, subject to sixteen generated scalar slots. Record invariants, other
field types, multiple aggregate inputs, laws and carrier results remain
outside this profile.

A single option, directly or as the only record field, starts with `None`.
Later cases use `Some` with the usual payload sequence starting at zero,
true or the empty string. Other records start with all options absent.
If there are optional fields, the next case sets them all present. With
two or more, each is then present alone in declaration order. During this
prefix payloads and required fields start at zero, false or empty. Later
cases sample presence and stagger the ordinary value sequence by field
position. The case budget may cut this sequence short. Even a completed
sample does not establish a proof. To visit every combination of boolean
and optional boolean fields, use [guided search](PROPERTY-GUIDED-V1.md)
with a large enough case budget.

The same sampled route admits `Result` and local variants with constructible
scalar, optional, and record payloads under the same sixteen-node and
eight-scalar-slot bounds. Recursive variant construction is unrolled to at
most three variant levels; a recursive edge at that boundary is omitted, and
an uninhabited or otherwise unsupported construction defers. Constructor selectors cycle in declaration order with mixed-radix
digits for nested cases. A small budget can stop before the full cycle.
The reported sample is a typed source constructor. Reduction changes one
component at a time and retains only a replay of the same failed clause.
A completed sample is not an exhaustive proof.

See [mixed fields](../benchmarks/cross-language-v1/ailang/record_fields.md)
for a failure that requires an empty title together with a missing count.

The compiler checks a generated caller that constructs each input
before calling the original function. Helper collisions have the same
diagnostic as for carrier results. The report retains the original
parameter name and type. Text payloads use SEMAPRAX string escapes
inside the reported value. For example, the
[optional text example](../benchmarks/cross-language-v1/ailang/optional-field.md)
reports `D { v: Some("") }` for `d`. The interpreter evaluates the original
postcondition. A failure in a different callee remains a runtime failure.

### Sample domain

A function states its sample domain in its `requires` clauses. When they give
both ends for an `i64`, `i32`, `u8` or `usize` parameter (zero is the lower
end of `u8` and `usize` without a clause), as `-1000 <= x && x <= 1000` or as two
clauses, every candidate for that parameter lies inside: a fixed case outside
moves to the nearer end, the first two sampled cases are the two ends, and
the rest spread over the whole interval. The comparisons `<`, `<=`, `>`, `>=`
and `==` with an integer literal count, on either side, alone or joined by
`&&`. A one-sided guard such as `x > 0`, a guard under `||`, and a bound that
is not a literal leave the full-range sample, and other clauses still filter.
[`--guided`](PROPERTY-GUIDED-V1.md) reads the same clauses, and also `!=`,
into an exact domain that it enumerates when it is small.

### `decreases` clauses

A `decreases` clause names an `i64` that gets smaller with every repetition. A
function has at most one, beside `requires` and `ensures`; a `while` has it after
its condition, beside its [invariants](WHILE-LOOPS-V1.md#invariants), and `loop`
before its body. For a size write a conversion, such as `decreases n as i64`.

```semaprax
module demo.measure;

@id("demo.total")
fn total(n: i64) -> i64
    requires 0 <= n && n <= 100
    decreases n
{
    let mut i = 0;
    while i < n decreases n - i {
        i += 1;
    }
    if n == 0 { 0 } else { i + total(n - 1) }
}

@id("app.main")
fn main() -> i64
{
    total(3)
}
```

While a case runs, the measure of a function is compared with that of the nearest
enclosing call of the same function, also through other functions and for a tail
call. The measure of a loop is compared with that of the iteration before. The
value before must be zero or more and the value after smaller. Otherwise the case
stops with the runtime reason `measure_not_decreasing`, and the function has the
member `measure_failure` for its first such case:

```json
{"decreases":"n","line":6,"call":{"line":8,"column":28,"text":"stuck(n)"},"before":"1","after":"1","arguments":[{"name":"n","value":"1"}]}
```

`line` is that of the clause, `call` the call that repeated the function, or `null`
for a loop. `--strict` fails such a report.

- The reference interpreter evaluates a function with a clause. Where it refuses
  the function, the reason is `decreases_clause`.
- `run` and compiled programs evaluate the measure at the start of the body and
  compare nothing. An overflow in it stops the program like any other.
- Sampled cases are not a proof of termination, and no solver discharges the
  clause. [`check --lint`](LINT-V1.md#a-loop-or-recursion-without-progress) finds
  a measure that stays the same or grows without running anything.
- `for` takes no clause; it always ends.
- A [`law`](FILE-LAWS-V1.md) takes no clause. A single file compares the measures of
  the functions a law calls, and one that does not decrease fails the law. The laws
  of a Project compare them too, also in the functions of other sources.

### Laws

A [`law`](FILE-LAWS-V1.md) states a fact over several calls, such as
`add(a, b) == add(b, a)`. It is sampled like a function, and the text of its
`ensures` clause is the proposition. After the seeded cases a law also takes
[inputs at its constants](FILE-LAWS-V1.md#sampling) for `i64`, `i32`, `u8` and
`usize` parameters. Its entry then has `boundary_cases`, `boundary_held` and,
when one of them stopped at run time, `boundary_runtime_failures`. Such a stop
adds its reason to `runtime_reasons` and is judged by `--strict` like a seeded
one, while `runtime_failures` and the summary count seeded cases only. An
input there that `requires` rejects is not counted. These inputs test the law
at the literals of the source and prove nothing about other values.

## Output

The report is canonical compact JSON with schema
`semaprax.property-tests.v1` and fixed key order: `schema`, `source`
(`path`, `revision`, `sha256` over the domain-separated exact source bytes),
`seed`, `limits`, `budget` (`used_functions`, `used_cases`, `used_nodes`),
`truncation` (`truncated`, closed `reasons`: `function_budget`, `step_budget`,
`byte_budget`, plus `omitted_functions`), `summary`, `functions`, and
`nonclaims`. Analyzed entries carry `stable_id`, `name`, `outcome`,
`signature`, clause listings, per-outcome counters, sorted `runtime_reasons`,
and either `counterexample` or `null`. Integer values are serialized as
decimal strings to keep the report JSON-number safe. Widened scalar values
render canonically inside quoted JSON strings: `i64` as bare decimal,
suffixed widths with their explicit `i32`/`u8` suffixes, `char` through the
canonical escape projection (`'a'`, `'\n'`, `'\u{10ffff}'`), and floats as
their exact big-endian IEEE-754 bit pattern — the same convention the
interpreter's envelopes use — so `-0.0`, infinities, and NaN results stay
distinguishable without relying on any platform's decimal formatting.

### Bulk brief projection

`semaprax properties <file> --brief [--strict]` prints JSON with schema
`semaprax.properties-brief.v1`, the `seed`, the full report’s domain-separated
`source.sha256` as `sha256`, `summary`,
`truncation`, and a `functions` array in full-report order. Each function has
`stable_id` and `outcome`. Deferred entries include their reason. Analyzed
entries include the integer `ensures` count, `cases_attempted`,
`discharged_cases`, `filtered_cases`, `runtime_failures`, and
`runtime_reasons`, plus `boundary_cases`, `boundary_held` and
`boundary_runtime_failures` when present.
A counterexample, when present, is the exact full-report `counterexample`
object. Names, signatures, requires, clause lists and measure detail are not
included.

The compiler constructs the full report first under the same `--max-bytes`
budget. The brief view adds no samples or authority. Exit status and standard error are the
same as for the full report with the same options, including `--strict`.
This bulk projection is separate from the guided brief format.

## Text and lists

`borrow str`, `string`, `usize`, and vectors of `i64`, `bool`, `i32`, `u8`, `usize`, `char`, `f32` or `f64` are generated. Scalar vectors may be owned or borrowed. For `Vec<string>` only a borrowed parameter is generated. Other lists and records outside the [optional input](#optional-inputs) profile stay deferred.

- The first cases use fixed texts and lists. The texts include the empty text,
  characters of two, three and four bytes, NUL, quotes, a combining character
  and 64 bytes of `a`. The first integers of the scalar lattice then fall inside
  those characters when used as an index. The lists include the empty one and
  ones whose sum overflows. A `str` is always valid UTF-8, so no invalid bytes
  are generated.
- Later cases draw up to 16 characters from a small alphabet, or up to 16
  integers. In such a function every other sampled `i64` lies in `-2..=18`,
  where an index or a count usually is.
- The additional scalar vectors begin with an empty vector and singleton scalar
  boundary values; floating vectors also include negative zero and both signs
  of the smallest subnormal. Later samples have at most 16 elements. Each
  element retains its declared width and floating-point bits; the report renders
  a typed source literal. The byte case uses `vec_of<u8>(...)` because
  `[255u8]` denotes a byte array. Reduction removes runs and tries zero for retained
  elements, keeping a candidate only if the same postcondition still fails.
  These are samples, not exhaustive proofs; nonfinite inputs remain excluded.
- A boolean list starts with `[]`, `[false]`, `[true]`, `[false, true]`,
  `[true, false]`, `[false, false]` and `[true, true]`. Fixed cases leave the
  parameter stream untouched. Later cases take the next draw modulo 17
  for length, then the low bit of each subsequent draw for one element.
  Building a list costs one step plus one per element. A witness such as
  `[false, true]` can be replayed as a typed source literal with
  `let flags: Vec<bool> = [false, true];` followed by the reported call.
  The generated argument remains private to property evaluation.
- A borrowed text list starts with twelve fixed cases in order. These cover
  the empty list, one empty string, ASCII, multibyte Unicode, an embedded
  NUL, duplicates, a relative path followed by a parent path, an absolute
  path, an absolute path after a safe entry, both separators, a 64-byte
  element and 16 identical elements. These are plain strings with no file
  access. Later draws use at most 16 elements of at most 16 Unicode scalars
  each. The bounds are 16 elements and 64 UTF-8 bytes per element.
- A `usize` is `0`, `1`, `2`, `3` or one of the three largest values first. Every
  other sampled one is at most 18, the rest cover the full range.
- These functions run in the reference interpreter, so a case computes what
  `run` computes, for every body the interpreter admits. A function over scalars
  changes to it at the first text, list or `usize` in its body.
- A callee's postconditions are checked here. A false one is the runtime reason
  `callee_ensures_violated`.
- One case may use 20,000 steps and build 1 MiB of text. More is the runtime
  reason `case_limit`, and the search continues. A generated text list costs
  one step plus one per element, including empty strings. Its bytes count
  toward both the text budget and the 65,536-byte invocation root limit. A checked failure outside
  arithmetic is reported as its status, `domain/code`.
- A counterexample is reduced before it is reported, with at most 256 probes,
  under the [reduction rules](PROPERTY-WITNESS-V1.md#search-and-reduction).

The report spells a text as a JSON string, which `semaprax interpret --arg`
takes unchanged for a `str` or a `string`, a size as its literal, such as `3usize`, and an integer list
as its literal, such as `[1, -2]`. A list has the
capacity of that literal, its length. The same call fails the same clause in the
interpreter and in native code. A text list is a compact JSON array of
strings inside the existing argument value field. Decode the array and
escape each string for source replay. This adds no CLI argument spelling
or checkpoint type. Sampling gives evidence only for the inputs evaluated.

Until 2026-12-23 the samples of a scalar parameter repeated after eight draws.
A report whose cases go beyond the fixed values can therefore differ from an
older one with the same seed.

## Widening — full Copy-scalar surface (2026-08-24)

Generation and admission widened from `i64`/`bool` to the full seven-type
Copy-scalar surface the interpreter engine already evaluates: `i64`, `i32`,
`u8`, `char`, `f32`, `f64`, `bool`. The envelope schema stays
`semaprax.property-tests.v1`; the widening is purely additive and legacy
reports over `i64`/`bool` signatures replay byte-identically. The closed
reason vocabulary shrank only by the four literal rejections that became
admissions (`float_literal`, `int32_literal`, `char_literal`,
`uint8_literal`) and by admitting bounded `while` loops; strings, records,
variants, generics, effects, method calls, match, and try remain closed with
the same reasons as before.

## Nonclaims

Property-Test Generation v1 performs no symbolic execution or SMT solving,
discharges no contract statically, minimizes no counterexamples, makes no
statistical coverage guarantee, is not a test runner, and executes no target.
Runtime failures are defined-language observations, not safety claims. The
tranche does not move any completion-matrix status.

## Evidence

```sh
cargo test --locked -p semaprax --lib properties::
cargo test --locked -p semaprax --test property_tests_v1 -- --test-threads=1
cargo test --locked -p semaprax --all-features --test language property_widen:: -- --test-threads=1
cargo test --locked -p semaprax --test language -- property_data::
```

For an opt-in single-function reduction and exact replay, see [Property witnesses](PROPERTY-WITNESS-V1.md).
