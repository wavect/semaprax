# Which alternate results does a contract admit?

Status: Experimental command reference.

Audience: developers and agents reviewing checked scalar contracts.

A working implementation can satisfy an imprecise contract. Run
[guided search](PROPERTY-GUIDED-V1.md) with `--mutate-results` to see
whether a different result for a passing input would also satisfy every
authored postcondition. The compiler substitutes values inside its checked
analyzer. Source, generated code and the program's actual result stay
unchanged.

## Review a single function

Save this example as `step.spx`.

```spx
module steps;

@id("steps.step")
fn step(x: i64) -> i64
    requires x >= 40001 && x <= 40003
    ensures result >= x
{
    x + 1
}

@id("app.main")
fn main() -> i64 { 0 }
```

```sh
semaprax properties step.spx --guided steps.step --mutate-results --brief --strict
```

All three inputs pass the original check. On the first one, the body
returns 40002 and the guarantee also permits 40001. The response includes
both values. Nine of 21 alternate results survive across the three calls.
Strict mode exits 3. If this function must advance exactly one step, add
`ensures result == x + 1` after the original clause. On replay with the
new source, the first clause rejects 12 alternatives and the second rejects
nine. Strict mode exits 0.

A survivor can be intentional. For example, a specification may allow any
answer in a range. A reviewer decides whether additional constraints belong
in the contract. Rejecting every tested integer alternative cannot establish
a unique permitted result over all integers. The separate
[strength preview](../scripts/graph_review/STRENGTH_PREVIEW.md) checks
uniqueness for its supported order predicates. The substitution experiment
can probe arithmetic such as `x + 1` and uses the actual return value.

## Search and evaluation

The [ordinary guided options and limits](PROPERTY-GUIDED-V1.md) apply.
The public library entry point is `semaprax::properties::mutate_results`
with the same arguments as `reduce_guided`. Results as well as parameters
must be `i64` or `bool`. The mode is opt-in. The original guided and bulk
reports retain their schemas and behavior.

For each selected input the compiler checks the guards, body and
postconditions in order. Only passing cases with at least one postcondition
qualify. For a Boolean result it tries the complement. For an integer it
tries the following in order, skipping overflow, the actual value and
duplicates within this case.

1. The predecessor and successor of the actual result.
2. Each integer argument in declaration order.
3. Zero, minus one, one, the signed 64-bit minimum and maximum.

Each alternate starts with the same arguments and a substituted `result`.
The compiler evaluates the original postconditions with lazy Boolean
operators, checked arithmetic and nested contract checks. The first false
postcondition rejects the alternate. A trap, a failed nested invocation,
an unsupported operation or exhausted evaluation budget is inconclusive.
A survivor has passed every clause. The search continues after a survivor
to show how often the contract allows other answers.

The substitution count and reduction of an actual postcondition failure
share `--max-probes` (0 through 4096, default 4096). Only remaining probes
can reduce a later actual failure. Exhausting the probe budget never skips
an ordinary input check. Baseline evaluation, substitutions and reduction
also share the one-million-step analyzer budget. Exhausting this budget
can interrupt the entire search. The 65,536-byte receipt limit includes
the terminal newline.

## Read and replay the evidence

The full `semaprax.property-mutations.v1` JSON uses the guided baseline
fields. In particular, `complete` describes input coverage. The separate
`mutations` object records these observations.

| Field | Meaning |
| --- | --- |
| `attempted` | Number of distinct substitutions tried, counting each input separately |
| `rejected`, `survived`, `inconclusive` | Disjoint counts summing to `attempted` |
| `by_clause` | Sparse counts by first rejecting zero-based postcondition index, with decimal JSON keys |
| `probe_limit` | True when a further substitution was skipped because of the probe budget |
| `first_survivor` | Null or the first `case_index`, ordered `arguments`, `actual` and `alternate` values |
| `first_inconclusive` | Null or the first unresolved substitution with its reason and nested failure details when available |

A zero or absent rejection count for a clause can mean earlier clauses
rejected its inputs. Clause counts alone cannot show redundancy.

`--brief` emits `semaprax.property-mutations-brief.v1` with baseline counts,
mutation counts, probe status and the SHA-256 `evidence` digest of the
complete receipt including its newline. The decisive `witness` is the
first surviving substitution or an actual reduced counterexample.
`--expand <sha256>` recomputes and emits the full evidence on an exact
match. `--verify <receipt>` requires the full bytes even for brief output.
An ordinary guided report cannot stand in for a mutation receipt.

| Strict exit | Brief outcome |
| --- | --- |
| 3 | An actual `counterexample` takes precedence, then any concrete `survivor` |
| 4 | Inconclusive baseline, `mutation_inconclusive` or `probe_limit`, without a decisive failure |
| 0 | `all_rejected` requires complete, clean baseline coverage with at least one pass and at least one substitution, all attempted alternatives rejected, and no skipped probes |

Without `--strict`, successful reporting exits 0. Mismatched evidence
exits 1 and invalid requests exit 2. Neither prints a receipt. No verdict
grants proof, execution or edit authority. The [focused tests](../tests/property_tests_v1/mutations.rs)
cover the arithmetic example, Boolean results, checked failures,
incomplete coverage and replay.
