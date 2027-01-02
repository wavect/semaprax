# File Laws v1

Status: As of the 25 December 2026 survey at `00c562822`, both `semaprax test` and `semaprax properties` sample laws. At `322668b6b`, `test` can also prove some laws for all inputs that meet the guard and return a value. See [decisions](#decisions) and [checks at `a07b112db` and `0f40ede41`](https://github.com/wavect/semaprax/issues/3072#issuecomment-8078758428).

Audience: language users, agent authors, and compiler contributors.

A law states a fact over several calls. It stands in an ordinary source file,
next to the functions it is about or in a test module.

```semaprax
module arithmetic;

@id("arithmetic.add")
fn add(a: i64, b: i64) -> i64
{
    a + b
}

@id("arithmetic.add.commutes")
law add_commutes(a: i64, b: i64)
    requires -1000 <= a && a <= 1000 && -1000 <= b && b <= 1000
{
    add(a, b) == add(b, a)
}

@id("arithmetic.main")
fn main() -> i64
{
    0
}
```

## Rules

- A law has an explicit `@id`, a name and named inputs. `requires` clauses are
  its guard and are optional. The body is the proposition, a `bool`.
- It has no result type, no `ensures`, no effect and no type parameter, and no
  input named `result`. A wrong form is `SPX-P104`.
- The proposition may use `let`, `if`, `match` and calls of effect-free
  functions, as the body of a function may.
- The compiler checks a law as an effect-free `bool` function with
  `ensures result`. A build treats it as a function that nothing calls, so in a
  Project it uses the types that the Project profile admits. The semantic graph
  lists the identities of the laws of a file in the trailing member `laws`.
- `law` is a word only before a name and `(`, at the start of a declaration. The
  names `contract` and `relational` belong to
  [native law files](NATIVE-LAW-DECLARATIONS-V1.md).

## Sampling

`semaprax properties <file>` reports a law like a function: the same inputs,
[sample domain](PROPERTY-TESTS-V1.md#sample-domain), reduction and `--strict`.
Its `ensures` text is the proposition. Give both ends of each integer input in the
guard to sample inside that interval.

`semaprax test <file.spx|project>` samples every law with the default options of
`properties`. A Project samples the laws of all its own sources, not those of
its dependencies. A law passes when at least one sample held and none was false:

```text
law arithmetic.add.commutes held on 64 samples, not proved
```

A seeded sample seldom lands in a short range such as `total >= 5000 && total <
5010`. After the seeded samples a law is therefore evaluated at every integer
literal that it, and each function that it calls directly or through others,
compares a value with, and at both neighbours of that literal: each `i64`,
`i32`, `u8` or by-value `usize` input alone at each of these values, then all of
them at one value, at most 256 inputs from at most 32 literals. The line counts
those that held apart, `held on 64 samples and 12 inputs at its constants`, and
every number of the 64 seeded samples is the one it was. A false one fails the
law like a false sample. `properties` reports them in `boundary_cases` and
`boundary_held`.

- The literals are those of the same four types, `5000`, `-3`, `200u8` and
  `5000usize`. A value goes to every such input whose type holds it, whatever
  the type of the literal. An input never takes a value outside its type: the
  neighbour below `0usize` or `0u8` and the one above `255u8` or the largest
  `usize` are left out, not wrapped.
- A value that no input of the law can hold takes no room under the limit of
  literals. Without a by-value `usize` input that is every value above the
  largest `i64`, so the neighbour above `9223372036854775807` costs a law over
  signed inputs none of its other inputs.
- The inputs are in ascending order of the values, input by input in the order
  of the parameters, and each value occurs once. The limit of 256 cuts the end
  of that list. `u32`, `char`, `f32`, `f64`, `bool`, text, lists and records
  get no such inputs, and neither does a literal that is not a direct operand
  of `==`, `!=`, `<`, `<=`, `>` or `>=`.
- An input that `requires` rejects is filtered and shows nothing.
- An input that stops at run time is treated like a seeded sample that stops:
  its reason is in `runtime_reasons`, the first measure that did not decrease
  is in `measure_failure`, and `--strict` and the rules below judge it. It is
  counted apart, in `boundary_runtime_failures` of `properties` and in
  `runtime_failures_at_constants` of `test --json`, each present only when it
  is not zero; `runtime_failures` stays the count of the seeded samples. The
  line reads `; 1 input at its constants failed at run time (division_by_zero)`.

These inputs are tests, not a proof. They show what the law does at the
literals that the source compares with and beside them, and nothing for a
value between two literals, for a constant that a computation produces, or
for a stop that needs two inputs at different constants. Only the decision
`proved` below covers every input.

## Decisions

`test` gives every law one of three decisions; `--json` has it in `decision`.

| Decision | When | Line |
| --- | --- | --- |
| `refuted` | an input that the reference interpreter evaluated is false | `failed <id>: … is false for total = 5000` |
| `proved` | the body reading of [`--contract-verdict`](CONTRACTS-AND-TESTS-FACTS-V1.md#contract-verdict) proves the proposition on every path through the law and the functions that it calls | `law <id> proved (body_paths): it holds wherever it returns a value; held on …` |
| `undecided` | neither | `law <id> held on …, not proved` |

A proof covers every input that meets `requires` and for which the law returns
a value; an input that stops at run time, for example by an overflow, is not
one. It is reached for calls of functions over integers and `bool` without
loops or recursion; any other law is undecided. Nothing is refuted without a
run: the only refutation is an input that the interpreter evaluated.

`test --fail-undecided` makes an undecided law fail with exit status 1. It
applies to a whole suite on the interpreter and does not combine with
`--target`, `--list`, `--case`, `--affected-by` or `--coverage`. Both
`--case <law-id>` and `--affected-by <id>` give the same decision as the whole
suite for each selected law, in `decision` of its `law_held` outcome beside `held` and
`held_at_constants`. `properties` and the MCP tool sample a law and do not try
the proof.

It fails, with exit status 1, when

- a sample is false; the line names the reduced arguments;
- no sample decided it, because the guard filtered every one or each failed at
  run time;
- a called function broke its own `ensures` in a seeded sample or an input at
  the constants that the reference interpreter evaluated. It evaluates a law
  with, for example, a `usize`, text or a list. A law over `i64` alone stays in
  the scalar evaluator, which
  [evaluates no postcondition of a callee](PROPERTY-TESTS-V1.md), seeded or at
  a constant: such a law can hold, or be `proved`, while a run of the callee
  stops at its `ensures`;
- it could not be evaluated. The line gives the reason that `properties` gives.

A sample that fails at run time, for example by an overflow, is no
counterexample. The line of the law counts these samples, and apart from them
the inputs at its constants that failed so.

| Command | Output for laws |
| --- | --- |
| `test` | one line per law; failures go to stderr |
| `test --summary` | the added line `laws N passed M failed` |
| `test <file.spx> --json` | the member `laws`; `passed` includes them |
| `test <project> --json` | lines on stderr; the envelope keeps its bytes |
| `check <project> --contract-verdict` | the clause `ensures[0]` of the law; for `requires`, how many of the seeded samples it let through |

With declared test inputs a Project prints the same report as a file.

In a Project a law is a [test case](PROJECT-TEST-SELECTION-V1.md) with its own
stable ID. `--list` names it, `--case <law-id>` samples it alone, and
`--affected-by <stable-id>` selects it when it calls or names the declaration,
directly or through other functions. Its row has `"kind":"law"` and no `fuel`;
`--max-steps` does not apply to it. Its outcome is `law_held` with the number of
samples in `held`, or `law_failed` with a `reason`.

`--coverage`, `--against`, and `--target native` or `wasm` do not sample laws.
With `--target` a note on stderr says so.

## Calls into another module

A law may call an imported function when the linked test or entry program of the
Project holds the law. That is so in scalar Projects, for a law in a module that
the entry or the test module reaches. In other profiles such a law fails with
`unresolved_call`; put it in the module of the functions it calls.
`semaprax properties` reads one file and refuses one with imports.

## Nonclaims and next step

Samples are no proof, and the proof above is the body reading alone. No law
reaches the Z3 or Lean routes: those take a
[native law](NATIVE-LAW-DECLARATIONS-V1.md) or a [Law Set](LAW-SET-V1.md), whose
propositions have no calls. The next step is a resolved-call profile for them:
replace each call of an effect-free, non-recursive scalar function by its body,
keep its checked arithmetic and `requires` as obligations, and export the result
as a relational law. A call outside that profile must stay undecided, never
count as proved.

## Evidence

```sh
cargo test --locked -p semaprax --test property_tests_v1 -- laws::
cargo test --locked -p semaprax --test project_cli_v1 -- declared_inputs::a_project_samples_its_laws
cargo test --locked -p semaprax --test project -- developer_loop::affected::laws_are_listed
```
