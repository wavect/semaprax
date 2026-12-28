# Contracts and Tests Facts v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: compiler contributors, semantic-workspace implementers, and
reviewers of contract and declared-test identity.

Contracts and Tests Facts v1 is an authority-free content-addressed inventory
derived from one already-admitted immutable `ProjectRevision`. It closes the
first bounded contract/test association gap without changing the frozen
`ContractsAndTests` node of Canonical Semantic Workspace Revision v1.

This object records compiler-admitted declarations and their contract clauses,
plus declarations selected by the Project's test-module convention. It is not
contract proof, test coverage, test execution, or a test result.

## Public API and bounds

`src/project/contracts_and_tests_facts.rs` exports:

```rust
pub const CONTRACTS_AND_TESTS_FACTS_SCHEMA: &str =
    "semaprax.contracts-and-tests-facts.v1";
pub const MAX_DECLARED_CONTRACT_FUNCTIONS: usize = 4096;
pub const MAX_DECLARED_CONTRACT_CLAUSES: usize = 16_384;
pub const MAX_DECLARED_TESTS: usize = 4096;
pub const MAX_CONTRACT_SOURCE_FACT_BYTES: usize = 256 * 1024;
pub const MAX_CONTRACTS_AND_TESTS_FACTS_BYTES: usize = 8 * 1024 * 1024;

pub struct ContractSourceFact { /* opaque */ }
pub struct DeclaredFunctionContractFacts { /* opaque */ }
pub struct DeclaredTestFact { /* opaque */ }
pub struct ContractsAndTestsFacts { /* opaque */ }
```

`derive` accepts an `Arc<ProjectRevision>` and its exact revision, reading only
retained admitted facts. `replay` also takes the expected digest and canonical
bytes, returning a fresh derivation only after exact Project, digest, shape, and
byte agreement.

## Contract association inventory

The `functions` array contains every retained function and function template,
sorted by stable-identity bytes. Each entry binds:

- `stable_id` and declaring `module`;
- `declaration_kind`, exactly `function` or `function_template`;
- ordered `requires` and `ensures` arrays.

Each clause binds phase, zero-based position, revision-scoped expression ID,
checked type ID, and canonical structured expression fact. Order is declaration
order and is never sorted or repaired. An empty array means no admitted clause
in that phase, not that an external contract is absent.

The structured expression fact is a compiler projection of checked HIR, not
the original source substring and not executable authority. Display-only
formatting is not independently authenticated by this object.

## Declared test inventory

The `tests` array is sorted by stable-identity bytes and is restricted to the
manifest-declared test module. It contains the admitted `main` declaration as
`test_main` and each compiler-admitted named test declaration as `named_test`.
A named test follows the ordinary Project test selector: an explicitly
identified, zero-parameter function returning `i64` whose display name begins
with `test_`. Helpers or skipped `test_` candidates of another shape are not
silently promoted into test cases.

This is a declaration inventory, not evidence that a test ran, passed, reached
a declaration, covered a clause, or proved behavior.

## Canonical document and identity

The top-level document contains exact keys:

```text
coverage_claimed
execution_claimed
functions
limits
nonclaims
project_graph_digest
project_revision
schema
source_authority
tests
workspace_revision
```

`coverage_claimed`, `execution_claimed`, and `source_authority` are always
`false`. The Project revision, legacy workspace revision, and semantic-graph
digest bind the inventory to the same admitted subject.

JSON is compact, recursively key-sorted, UTF-8, and terminated by one LF. The
fact digest is lowercase SHA-256 over:

```text
"semaprax.contracts-and-tests-facts.digest.v1\0"
|| u64le(byte_length)
|| exact_canonical_bytes
```

Arrays retain their specified semantic order. Replay rejects malformed,
noncanonical, stale, cross-Project, reordered, substituted, truncated,
extended, oversized, or self-consistently reminted submissions.

## Diagnostics

| Code | Meaning |
| --- | --- |
| `SPX-G574` | Invalid digest syntax, malformed/noncanonical facts, invalid fixed claims or inventory, duplicate identity, or exceeded bound. |
| `SPX-G575` | Stale Project selector, fact digest, Project association, or exact replay mismatch. |

Existing Project-admission and checked-HIR diagnostics retain precedence when
the input Project itself cannot be admitted.

## Compatibility and nonclaims

The exact ordered nonclaims are:

```text
not_a_program_root_segment
no_contract_proof_or_coverage_claim
no_test_execution_or_result_claim
no_source_execution_or_publication_authority
```

The standalone facts object is not itself a ProgramRoot segment. The additive
[ProgramRoot v3](PROGRAM-ROOT-V3.md) binds its schema, digest, and byte count by
descriptor; it does not embed or trust submitted fact payload bytes.

This version changes no Canonical Semantic Workspace Revision v1,
`ContractsAndTests` v1 node, ProgramRoot v1/v2, Project, managed Workspace,
Semantic Workspace Image, HIR, Graph, source, test report, execution result,
query, transaction, service, or target artifact byte or digest.

## Focused local evidence

The current three-case Workspace selector passes locally. It exercises exact
derivation and replay; function/template and ordered requires/ensures
association; ordinary named-test selection including exclusion of a
parameterized `test_` helper; a contract change and one combined
function/test-body-only change; stale selection; noncanonical trailing bytes;
phase mutation; a self-consistent
fact remint; the complete-document byte ceiling; and the fixed false
coverage/execution/authority claims:

```sh
cargo test --locked -p semaprax --test workspace \
  contracts_and_tests_facts::
```

The gate establishes only the bounded association and declared inventory in
this document. It does not establish contract proof, coverage, test execution,
test results, or any authority.

## Contract verdict

```sh
semaprax check <file|project> --contract-verdict [--include-dependencies] [--require-proof] [--json]
```

This command composes existing routes over one held Project revision and
writes nothing: the Project check, every `requires`, `ensures` and record
invariant clause of the project sources, property sampling, the tests and
`lock --verify`. It calls no external solver. Types, effects and ownership are checked
statically, and a clause counts as proved only in the narrow cases below.

A single file needs no manifest: the command accepts what `check <file>`
accepts, runs the file's `test_` functions and, only to observe its contracts, a `main`
without effects, samples its functions
and laws, and has no lock (`"lock": "not_applicable"`, `source_path` in place of
`project_revision`). For a Project it accepts what `check <project>` accepts.
The clauses of a dependency's sources are listed and judged only with
`--include-dependencies`, those of functions that nothing calls too, unless the
dependencies are too large to check in full. Sampling for this verdict checks the postconditions of callees, unlike
`properties`. A part that cannot run, such as tests or the sampling
of one source, is reported with its reason on the clauses that needed it.

What stays out of reach: an input that `check` refuses. A single file with
imports (`SPX-G172`) or without `main` (`SPX-T105`) is judged as part of its
Project. A Project whose profile refuses a signature (`SPX-G174`) does not
pass `check` either; a module of it that stands alone can be judged as a file.

| Clause status | Meaning |
| --- | --- |
| `proved_statically` | The clause holds whenever it is evaluated and cannot fail then. |
| `run_time` | Only the run-time guard stands. The clause held in passing tests or on sampled inputs, which is evidence and no proof. |
| `not_checked` | This command never evaluated it. |
| `counterexample` | A test or a property sample violated it, or its function was run on arguments that do. |

| Verdict | Meaning | Default exit |
| --- | --- | --- |
| `counterexample` | A clause was violated. | 1 |
| `failed` | The tests failed or `semaprax.lock` disagrees. | 1 |
| `incomplete` | No `semaprax.lock`, tests that this profile cannot interpret, a `test_` function that is not a case, or a clause that was not checked. | 1 |
| `proved` | Every part ran and every clause is `proved_statically`. | 0 |
| `not_proved` | Every part ran; at least one clause rests on its run-time guard. | 0 |
| `no_contracts` | Every part ran and there is no clause. | 0 |

With `--require-proof`, only `proved` exits 0. Every other computed verdict
exits 1, including `no_contracts` and `not_proved`. This requires at least one
clause in the selected scope and static proof of every such clause under the
same rules and premises. It changes neither the human report nor the JSON
bytes. It adds no solver or certificate check.

Supply the flag once after `--contract-verdict`, in any order with the other
options. It applies to both files and Projects. Only Projects accept
`--include-dependencies`. Duplicate or misplaced flags and combinations with
`--emit-certificate` or `--replay-only` are usage errors (exit 2).

The member `reasoning` of a proved row names what decided it, and is `null`
otherwise. `counts.proved_statically` counts these rows apart from `run_time`.
The three reasonings below look at the clause alone. Such a clause holds
whatever the function does, so it promises and requires nothing
(`SPX-LINT012` reports most of them): it needs no run-time guard, and says
nothing about the program.

| `reasoning` | Decided by | Example |
| --- | --- | --- |
| `constant` | Literals alone. | `1 < 2` |
| `identity` | The shape of the clause, or nothing unsigned lying below zero. | `x == x`, `a \|\| !a`, `n >= 0usize` |
| `interval` | The values of one name, from its type and literals. | `x > 0 \|\| x < 5` |

Only names, literals, `!`, `&&`, `||` and comparisons qualify. A clause with a
call, arithmetic, a field or an index is never decided this way, so wrapping and
overflow do not arise; nor is a written negation whose value leaves its type.
Record invariants, generic functions and clauses of law sources are not judged.

### Decided from the body (`body_interval`)

An `ensures` clause made of comparisons of `result`, parameters and written
values, joined by `!`, `&&` and `||`, is also judged from the body. The function must take and return
`i64`, `i32`, `u8`, `usize` or `bool`, declare no effect, and use only `let`, assignment, `if`, the
operators, the checked conversions between those integer types and calls of
functions that take and return the same types without an
effect: no recursion, generic call, loop, early exit, record or text. A function
that calls itself, directly or through others, is left alone, and so are its
callers.

The order matters when checks share a work limit. Each pass considers
functions in ascending identity order. A caller whose last callee finishes
earlier in that pass runs in the same pass. A caller whose identity has
already been passed waits for the next one. The scheduler records reverse
call edges so it can reproduce that order without repeatedly checking
blocked functions. The focused tests in `src/cli_driver/lint/body/order.rs`
compare the order and call flags against the original scans.

Each value gets an interval. `requires` narrows the parameters where it compares
them, a branch narrows by its condition, and the values of two branches are
joined. `+`, `-`, `*`, `/`, `%` and negation follow the checked arithmetic: an
operation that can overflow or divide by zero for some value of its operands
gives every value of its type, never a wrapped value. Nothing else is remembered about how
values relate, so `ensures result >= value` for `{ value }` stays at run time.

A clause is proved when it holds for every value of the intervals, which means
whenever the body returns; a body that fails returns nothing. It is refuted only
when it holds for none of them and the function, run on the ends of the
parameter intervals and on -1, 0 and 1, met `requires` and made it false. The
row is then a `counterexample` whose evidence starts `refuted from the body:`
and names the arguments, each
moved toward zero and toward the integers written in the function while the
refutation still holds. When `requires` admits no value here, nothing is
claimed.

When a counterexample has a source replay, its evidence ends with a call to
paste into a test, as in `average(-5, 2)`. Methods, laws,
record invariants and generic functions get no call. A view, an infinite
float or another argument without a faithful spelling also rules out advice.

For sampled `Vec<i64>` arguments (including borrows) and `borrow Vec<string>`,
the suggested block binds a typed owner for each vector before the call.
For example, `{ let sample0: Vec<i64> = []; first(sample0) }` keeps the
element type even when the witness is empty. The report retains the original
argument values. Only the suggested source uses SEMAPRAX string escapes,
so a JSON element `"a\u0000b"` becomes `"a\u{0}b"`. Other borrowed parameters
still rule out advice. A block replays the sampled inputs in the declaring
module. It does not import the function or run a test.

Plain `check`, `check --lint`, their `--sarif` form and the language server
report the refutations from the body and the
`ensures` that a property sample breaks, each a call that was run, as
`SPX-S114` warnings on the clause beside `verified`; the exit status
is unchanged without `--fatal-warnings`. No test or `main` runs for this and no
path is walked. Nothing runs for a file without the word
`requires` or `ensures`, or for a Project unless a listed function states a
clause or calls lead from one to a `requires`, in a dependency too. The concrete runs of one file or Project stop after 2,000,000
evaluated expressions, so a file without the warning may still have a clause
that `--contract-verdict` refutes. `check`, `--lint`, the SARIF form and the
language server read them from what loading the Project checked.

A call is read through the contract of the callee, not its body. A callee
checks its `ensures` when it returns, so the value of a call meets them. The
decision is sound on that condition alone, and the guard of a callee clause is
itself only a run-time check unless the clause is proved. So there are two
cases:

- The caller's clause follows from the callee clauses that are proved here. It
  is `proved_statically` with reasoning `body_interval`.
- It needs a callee clause that is not proved. It is **not** counted as proved:
  its status stays what tests and samples show, its `reasoning` is
  `body_interval_assuming_callees`, and `rests_on` lists the callee clauses,
  as `["aff.id ensures[0]"]`. Such a clause cannot fail unless one of those
  guards fails first.

A caller is also run on the ends of its parameter intervals and on -1, 0 and 1.
When a run that meets its `requires` calls a function with arguments that the
callee's `requires` refuses, that `requires` row of the callee is a
`counterexample`, and the evidence names the caller and both argument lists.
The ranges alone never report this.

A row decided this way has the member `derivation`: the interval of each named
value at the clause, as decimal strings, `{"result":["0","9"]}`. Parameters have
the values they were called with.

Property sampling reads one source at a time and defers a function it cannot
evaluate, for example one that calls another module; only the tests speak for
it then, and only for functions they called while all of them passed. The
human report starts every `run_time` row with `sampled, not proved:`.
Generic and method clauses are listed too. A Project that fails its check
prints its diagnostics and no verdict. `--json` prints one
`semaprax.project-contract-verdict.v1` object, with the same `scope` and
`premises` as the text. The owning gate is
`project::developer_loop::verdict`.

### Path by path (`body_paths`)

What the intervals leave open is tried path by path. An `ensures` clause is
`proved_statically` when no path through the body that meets `requires` and
returns can make it false or fail while evaluating it. A path knows what its
own conditions, completed operations, types and proved callee clauses say, as
differences between values, so `clamp` bounds and `result == left + right`
are decided, and `high - low` is positive where the path has `low < high`.
Sums, differences and products with a constant are compared as sums of
terms, so `value + value` is `value * 2` where neither can overflow.
A remainder is smaller than its divisor, and a product with a constant is
divisible by it.
Fields of record parameters, constructed records and record
results are values of their own; record invariants are not assumed. `match`
follows its arms, patterns and guards, over numbers, bools, variants and
records. A callee may take records, vectors and views that it cannot share.
Lengths of byte views and vectors are followed through `bytes_zeroed`,
`bytes_copy`, the `as_slice` views, `vec_with_capacity` and `vec_push`;
`byte_get` and `vec_get` give an unknown element. A function left open is
walked once more: after each statement, the paths that bind the same values
are taken together, and the one path keeps only what all of them say (several
arms of a `match` that give the same `bool`). That walk also reads the body of
a callee that states no `ensures`, such as a predicate or a named constant, or
that has no loop and calls only conversions and vector and byte operations, in
place of its call, two deep; a clause may call such a one if it states no
`requires` either. More than 64 paths, field
assignment, other vector and byte operations, `for` over values, `?`,
recursion and effects decide nothing.

A `while`, and a range `for`, which is one, is followed without a written
invariant. For each value of the `bool`s
that the loop assigns, the head of the loop is described by upper bounds on the
difference between an assigned number, or the length of an assigned vector, and
zero, an unchanged value or another assigned one. The bounds start as the entry
has them; what an iteration does not keep is weakened at most three times and
then dropped, until an iteration from the described head stays inside it. What
remains holds on entry and after every iteration, so it holds where the
condition turns false. `continue` returns to the head; a state at `break` joins
those at the end of the loop, and a `return`, in a loop or not, is one more way
for the body to end. A clause about a sum or product of an unbounded number of
iterations is not decided.

The work is bounded. It counts terms compared, facts scanned and path entries
carried: at most 40,000,000 for a function and 200,000,000 for all functions of
a file, taken callees first. A clause past either stays undecided, the same way
on every machine.

### Loop invariants (`body_invariants`)

A function with a loop [`invariant`](WHILE-LOOPS-V1.md#invariants) is read once
more, and each invariant is a row of its own with the phase `loop_invariant`. A
row is `proved_statically` only when all of this is shown, for every call that
meets `requires`:

1. the invariants hold where the loop is entered;
2. one pass from any state in which they and the condition hold keeps them, also
   a pass that `continue` ends;
3. behind the loop, where the condition is false, after a `break` and at every
   `return`, the `ensures` holds (the row of an invariant does not need this);
4. no operation on the way stops the run: each `+`, `-`, `*` and negation fits
   its type, no divisor is zero and each index is inside its list, in the
   clauses too. A callee is read in place of its call, with its contract.

Otherwise the row stays `run_time` or `not_checked`, its `reasoning` is
`body_invariants_open`, and the evidence and `rests_on` name the first step that
is not shown: `the loop invariant is not shown to hold at entry (line 9)`, `one
pass is not shown to keep the loop invariant (line 9)`, `this is not shown where
the function returns (line 5)` or ``the result in line 10 is not shown to fit
`i64` ``. That is no refutation; a run that makes an invariant false is a
`counterexample` with its step, `false after a pass when main ran`.

Whether the loops end is said apart:

| `reasoning` | Shown |
| --- | --- |
| `body_invariants_total` | all of the above, and each loop has a `decreases` that is zero or more when a pass begins and smaller after it |
| `body_invariants` | all of the above; partial correctness, for a call that returns: `it is not shown that every loop ends` |

With `requires n >= 0 && n <= 1000`, the `sum` of
[that section](WHILE-LOOPS-V1.md#invariants) is proved with
`body_invariants_total`. Without the upper bound it is not: the sum of enough
numbers leaves `i64`.

Values are polynomials over whole numbers, so `s + i` equals
`(i + 1) * i / 2` where `s == i * (i - 1) / 2`: a division by a written number is
exact where every remainder of its unknowns gives zero. The bounds that the
assigned numbers have where the loop is entered are tried as invariants too, so
`i >= 0` for a counter from 0 need not be written. Facts are combined linearly,
and small ones are multiplied with each other once. `if`, `break`, `continue`,
`return`, nested loops, fields of records that are read, the length and the
elements of lists and byte views, and calls without recursion, four deep, are
followed. A changed list, text or field, `match`, `?`, a constructed record, a
closure, a `for`, a generic call and an effect are not: then the evidence names
the line. The work of a function is bounded, the same on every machine.

### Divisions, indexes and arithmetic

The verdict also counts the operations that can stop a run: a division or a
remainder, an index (`vec_get`, `vec_str_at`, `vec_field`, `byte_get`), and an
integer `+`, `-`, `*` or negation. Each is one of three:

| Status | Meaning |
| --- | --- |
| `proved` | the intervals of the body reading show that no value of its operands fails, for every call that meets `requires` |
| `refuted` | a run of the function on arguments that meet `requires` stopped there; `evidence` has the arguments and the call |
| `guarded` | the check at run time stands, and nothing more is known |

`requires count > 0` proves `total / count`. An index is guarded, and so
is every site of a function outside the class of the body reading, of a
recursive function and of a contract clause. In a function whose
[loop invariants](#loop-invariants-body_invariants) are proved every site of the
body is `proved`, an index too. Nothing is `proved` without the
intervals or that proof, and nothing is `refuted` without a run.

The text has one line, `run-time checks: N division, index and arithmetic
sites: P proved never to stop, R refuted by a run, G guarded at run time`, and
one line `always stops: <path>:<line> …` for a refutation that is certain: a
run of a function without parameters. `--json` lists every site in
`sites.rows` with `path`, `line`, `text`, `kind`, `status`, `certain` and
`evidence`. The sites do not change the verdict word or the exit status.

Plain `check` and `check --lint` report a stop that is certain when `main`
runs as an `SPX-S114` warning at the operation, with the call and the values:
`this operation stops the program: every run of `main` stops here in the call
`avg(10, 0)`: `10 / 0` divides by zero`. One run of `main` decides it, in a
file with or without contracts; in a Project it is looked for where the
refutations are. A `main` that prints is run as well: `println(avg(10, 0));`
gets the warning. Printing changes no value and skips no stop, so the run
evaluates the numbers that a print formats, in order, and steps over the
write; nothing is written. A `main` with any other effect (arguments, input,
files, the network), one that formats a text that a call gives, and one that
uses the count that a write returns are outside the class and get none.

## Contract certificates

`semaprax check <file|project> --emit-certificate` writes one
`semaprax.contract-certificate.v1` object to standard output: a certificate for
each `ensures` clause that the rule `linear-paths.v1` shows. It writes no file;
a Project keeps it as `semaprax.proof.json` beside `semaprax.toml`.

The object has `schema`, `rule`, `scope`, `premises` and `certificates`. A
certificate has:

- `function`, the stable id, and `clause`, the `ensures` counted from 0;
- `clause_digest`, the SHA-256 of
  `semaprax.contract-clause.v1\0<function>\0<clause as written>`;
- `source_digest`, the SHA-256 of the whole source file;
- `obligations`, one `{"facts":[[index,multiplier],..],"goal":d}` for each
  thing to show, in order. It holds neither a compiler version nor a solver
  trace.

- `loops`, only when the body has a loop: one row for each, described under
  [Loop heads](#loop-heads).

A replayer walks the function, taking every branch in source order. On each
path it lists linear facts `f <= 0` (parameter and result ranges, `requires`,
the branches taken, `+`, `-` and multiplication by a constant) and, at the end,
what must be shown, `g <= 0`; `1 <= 0` says that no run takes a path on which
the clause is false. Arithmetic inside an `ensures` must also be shown to stay
in range. An obligation is replayed when the sum of `multiplier * fact` minus
`d * g` is a constant `k` with `k + d >= 1`. That is one addition: a replayer
does not search.

The rule reads pure functions over integers, `char` and `bool` with `let`,
assignment of a whole name, `if`, `match` on a scalar with literal,
alternative, binding and wildcard patterns and guards, comparisons, `&&`,
`||`, `!`, the checked integer conversions and the arithmetic above. A product
or quotient of two variables is any value of its type.

A call with scalar arguments by value and a scalar result is any value of its
type that meets the callee's `requires` and `ensures`, which the callee checks
before it returns. A certificate lists each clause used so under `assumes`,
with its function, phase, index and digest. A replayer takes exactly those as
premises and never as shown: the callee's own `ensures` needs its own
certificate. A changed premise makes the certificate stale.

#### Loop heads

A row of `loops` is
`{"loop":id,"changed":[variable,..],"facts":[{"terms":[[variable,k],..],"constant":c},..]}`.
`loop` and each variable are the checked identities of the condition and the
binding. A fact reads `c + sum of k * variable <= 0`.

A replayer takes the row as a claim. For each way into the loop it shows every
fact there, gives each variable under `changed` a new unknown value of its type,
assumes the facts, runs the condition and one pass of the body, and shows every
fact again at the end of the pass. Every other variable must hold at that point
what it held at the head. After the loop it goes on from the head with the
condition false. These obligations come first in `obligations`, in walk order.

Each time a loop is walked its variables are new, so two walks of one loop never
share a value. A callee is read by its contract, so no callee loop is walked.

A certificate is refused when a fact is not shown, when an unlisted variable
changes, when a row names a loop or variable that is not there, or when the body
cannot be read with its rows. `--emit-certificate` looks for facts among bounds
against entry values, zero and the condition's constants, orders between two
variables and `v == k * w + c` for `k` in 1, 2, 3 and -1. A loop that needs
another fact has no certificate.

When the rule does not read a body, it tries the clause over every result, so
a clause that holds by itself still gets a certificate.

A clause that `--contract-verdict` calls proved and that gets no certificate is
printed on standard error by `--emit-certificate`, with the rule that proved it
and why this rule has none, and listed under `left_out` in the file. The
run-time guard stays. Without certificates today are:

- `requires` rows;
- clauses that need a loop fact outside the search above, a loop over a
  collection, or `break`, `continue` or `return`;
- records, variants, fields and `match` over them;
- vector, byte and string operations and their lengths;
- equal values of equal calls or equal products, which are two values here;
- remainder bounds, interval products and quotients, and the order facts of
  subtraction and remainder;
- a callee walked in place of its call: here it says only what its contract
  says.

`semaprax check <file|project> --replay-only [--json]` accepts stored
certificates only: `semaprax.proof.json` for a Project, `<file>.proof.json`
beside a file. It runs no prover, names every replayed `ensures` and every one
without a certificate, and exits 1 when any is without one, or a certificate is
stale or fails.

### In a package

A `semaprax.proof.json` beside `semaprax.toml` is optional. When it exists,
`semaprax lock` replays every certificate in it and records
`evidence: {path, digest}` in `semaprax.lock`; a certificate that is stale or
fails stops the command. A lock without the file is unchanged. When the lock
names the file, `semaprax check <project>` requires the whole lock to verify:
a missing, changed, stale or failing certificate is `SPX-J123`, and so is any
other drift of that lock. The file is made from the checked sources, the
dependencies' included, and travels with the consumer's project; dependency
subject envelopes do not carry it.

The source of the format is `src/proof_export/contract.rs`.
