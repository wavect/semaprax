# Arithmetic contract refinement

Use [refinement.py](refinement.py) to review one stable function across
two checked sources. A change can weaken the contract even if the body
always returns the same answer. The [measured example](../../docs/RATTLE-TWENTY-SEVENTH-REVIEW.md)
shows how to reproduce that case.

## Run and replay

Use the private Python environment described in [body checks](BODY_PROOF.md#run)
with the bundled `z3-solver==5.5.0.0` library. Set absolute paths for the
trusted compiler, Python, both source files and an existing private scratch
directory. Run from the repository root. No installation or network is needed
during comparison.

```sh
tool=scripts/graph_review/refinement.py
compare_step() {
  "$PYTHON" -I -B "$tool" --compiler "$SPX" --scratch "$SCRATCH" \
    --before "$BEFORE" --after "$AFTER" --root bounds.step "$@"
}
compare_step > "$SCRATCH/full.json"
compare_step --verify "$SCRATCH/full.json" --max-bytes 1536
```

A reproduced break exits 3 on both calls. Save stdout even for exits 3
and 4. Supply the same policy flags for replay. Select the old source
independently of the candidate. A weak baseline can still pass.

Both functions must have the same persistent ID, positional parameter types
and result type. A parameter rename preserves alignment. The tool uses
the [body profile and bounds](BODY_PROOF.md#limits-and-trust) for pure,
call-free functions with zero to four by-value `i64` or `bool` inputs and
one scalar result. It checks the module inventories and proves the selected
body on each side before comparing them. Use [baseline review](AGAINST.md)
for changes to interfaces, effects or other declarations.

## What a witness means

For version i, let Pᵢ(x) mean that every ordered requirement safely accepts
the input. Qᵢ(x,y) means every ordered postcondition safely accepts the
independently chosen answer y. Fᵢ(x) is the actual return. The checked
arithmetic and lazy evaluation rules apply to all three. Subscripts 0 and
1 denote the original and the candidate. Each row asks whether an example
exists.

| Query | Condition | Policy that rejects a witness |
| --- | --- | --- |
| `lost_input` | P₀ and no P₁ | Default |
| `gained_input` | P₁ and no P₀ | `--equivalent` |
| `added_result` | Both admit x, Q₁ accepts y and Q₀ rejects it | Default |
| `removed_result` | Both admit x, Q₀ accepts y and Q₁ rejects it | `--equivalent` |
| `before_ambiguous` | P₀ and Q₀ admit y different from F₀(x) | Informational |
| `after_ambiguous` | P₁ and Q₁ admit y different from F₁(x) | `--require-unique` |
| `changed_return` | Both admit x and F₀(x) differs from F₁(x) | `--same-return` |
| `shared_input` | Both admit x | Required for success |

Flags combine. For example, `--equivalent` alone permits different
implementations of the same ambiguous contract. Add `--same-return` to
require the same behavior on shared inputs. Uniqueness covers each side's
own domain, including new inputs. Each prior body proof establishes a
nonempty domain, safe execution and at least one permitted result for
every admitted input. This makes a search for a second answer sufficient.

Each solver call gets 1,000 ms and 100,000 resource units. A satisfiable
model must survive a fresh check with its typed values fixed. If a permission
query remains unknown, the checker can substitute the paired ambiguity
witness into all its conditions, and vice versa. A successful retry records
`recovered_from`. Failure to validate one example leaves the general question
open. Only an unsatisfiable general query rules out a witness.

For each positive query, a separate evaluator checks both graphs in
execution order. It substitutes a literal into a private copy for a
hypothetical answer and records false predicates and arithmetic faults
separately. The original interpreter runs the real bodies once per distinct
input on each side. Its typed return or rejecting requirement must agree,
including the function, clause identity and index on rejection. These
calls establish what the implementation did with x. They cannot establish
that it returned a hypothetical y.

## Decisions and evidence

| Exit | Meaning |
| --- | --- |
| 0 | `compatible` under the requested policy, both proofs complete, all queries answered and at least one shared input |
| 2 | Refusal, including malformed requests, mismatched signatures, replay disagreement, stale evidence or an insufficient byte budget |
| 3 | `breaking` with a required witness, even if a separate query is unknown, or `refuted` with a reproduced body proof counterexample |
| 4 | `incomplete` without an established violation, including inconclusive checks, missing guarantees or an empty domain |

The full `semaprax.contract-refinement.v1` JSON binds the sources, graphs,
compiler, analyzer, Python, solver, limits and policy. `--verify` regenerates
the full receipt and compares exact bytes including the final newline.
A changed model or a different timeout outcome can prevent exact replay.
The receipt cannot select the source, compiler, root or policy.

`--max-bytes` projects `semaprax.contract-refinement-brief.v1` after any
verification. It keeps the full receipt digest, decision, signature,
policy, blockers and query statuses. Complete witness groups follow in
priority order with violations first. `omitted` counts omitted query names.
The header must fit. A brief cannot serve as a replay receipt.

The trusted inputs include the local toolchain, graph translation and
solver. The command produces read-only review evidence. It issues no
independently checkable proof certificate and makes no claim about
production machine code or behavior outside the profile.
