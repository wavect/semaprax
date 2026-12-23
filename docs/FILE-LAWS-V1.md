# File Laws v1

Status: `law` declarations sampled by `semaprax test` and `semaprax properties`; no static proof.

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

It fails, with exit status 1, when

- a sample is false; the line names the reduced arguments;
- no sample decided it, because the guard filtered every one or each failed at
  run time;
- a called function broke its own `ensures` in a sample that the reference
  interpreter evaluated;
- it could not be evaluated. The line gives the reason that `properties` gives.

A sample that fails at run time, for example by an overflow, is no
counterexample. The line of the law counts these samples.

| Command | Output for laws |
| --- | --- |
| `test` | one line per law; failures go to stderr |
| `test --summary` | the added line `laws N passed M failed` |
| `test <file.spx> --json` | the member `laws`; `passed` includes them |
| `test <project> --json` | lines on stderr; the envelope keeps its bytes |
| `check <project> --contract-verdict` | the clause `ensures[0]` of the law |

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

Samples are no proof. No law reaches the Z3 or Lean routes: those take a
[native law](NATIVE-LAW-DECLARATIONS-V1.md) or a [Law Set](LAW-SET-V1.md), whose
propositions have no calls. The next step is a resolved-call profile for them:
replace each call of an effect-free, non-recursive scalar function by its body,
keep its checked arithmetic and `requires` as obligations, and export the result
as a relational law. A call outside that profile must stay sampled, never count
as proved.

## Evidence

```sh
cargo test --locked -p semaprax --test property_tests_v1 -- laws::
cargo test --locked -p semaprax --test project_cli_v1 -- declared_inputs::a_project_samples_its_laws
cargo test --locked -p semaprax --test project -- developer_loop::affected::laws_are_listed
```
