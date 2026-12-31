# Parametric template proofs

Use `prove_templates.py` to check v14 and v34 graph templates before
instantiation. Run from the repository root with absolute paths for a
trusted Python 3.13 environment with `z3-solver` 5.5.0.0, the compiler
and private scratch. The shared tool inventory binds the solver even
though the partition enumeration itself uses Python.

```sh
template_proof() {
  file=$1
  shift
  "$PYTHON" -I -B scripts/graph_review/prove_templates.py \
    --compiler "$SPX" --scratch "$SCRATCH" --source "$file" "$@"
}
cases=benchmarks/cross-language-v1/vera/calls
template_proof "$cases/generic_good.spx" > "$SCRATCH/good.json"
template_proof "$cases/generic_good.spx" --verify "$SCRATCH/good.json" --compact
template_proof "$cases/generic_bad.spx" --compact
```

The final command should exit 3 and show two distinct classes. The
[concrete proof](CALL_PROOF.md) can then check a real specialization.

The checker supports pure value arguments with owner-bound type parameters
or Boolean types, equality, Boolean expressions, immutable local bindings
and conditionals. It checks up to four type parameters, four arguments,
eight clauses per phase and 512 expression visits per abstract valuation.
Unsupported syntax, missing guarantees and empty precondition domains
give incomplete results.

For each type parameter the tool enumerates canonical equality partitions
of its input values. Boolean inputs range over both values. Each domain
is nonempty. Equality and control flow cannot distinguish two valuations
with the same partition and Boolean choices. The finite enumeration
therefore covers the admitted fragment for arbitrary nonempty equality
types. Countermodels list type identifiers and partition labels or Boolean
values. A given concrete type might have too few distinct values to
realize a countermodel. Only a separate replay establishes an interpreter
failure.

The full receipt pins source, graph, compiler and review tools. `--compact`
includes a digest of the full receipt. `--verify FILE` accepts only an
identical full receipt regenerated from current inputs. `--max-bytes N`
refuses oversized output. Exit codes are 0 for proved, 3 for refuted,
4 for incomplete and 2 for refusal. A module with no templates is incomplete.
This proof carries no runtime authority and does not establish concrete
execution or resource bounds.

## Prove an unused template in a locked package

From the repository root, select the absolute path of a consumer's
`semaprax.toml`, a package name and the persistent ID of one template
in that package. Use the same trusted tools and private scratch as above.
The [test fixture](../test-locked-templates.py) uses these names.

```sh
locked_proof() {
  "$PYTHON" -I -B scripts/graph_review/prove_templates.py \
    --compiler "$SPX" --scratch "$SCRATCH" --project "$MANIFEST" \
    --package vendor.math --template vendor.math.select "$@"
}
locked_proof > "$SCRATCH/selection.json"
locked_proof --verify "$SCRATCH/selection.json" --compact
```

The existing lock must verify. The tool never writes it. For a scalar
project it uses the [locked contract projection](VERIFY-CONTRACTS.md#verify-a-locked-dependency)
and its inventory of provider file digests. The entry must be admissible
to that command. For a joined program it compares the compiler's fresh
[program lock](../../docs/PROJECT-PROGRAM-V1.md#program-lock-v1) with
the complete saved bytes. Both routes require one selected external
package. The tool checks the exact file digest before extracting the
canonical source from the subject. It recompiles this source and matches
the provider module and source revision before checking the selected ID.
Keep inputs quiescent. It repeats the checks before releasing the proof.

The full `semaprax.locked-template-proof.v1` receipt binds the selection,
project, lock, projection, provider subject and tool inputs. Only the
selected template contributes to the verdict. The `instances` array
lists instances in the provider module itself and may be empty. Use
[locked entry proofs](VERIFY-CONTRACTS.md#verify-a-locked-dependency)
for concrete calls from a consumer. The compact view retains the
selection, subject digest, assumptions and full receipt digest.

The theorem assumes equality is an equivalence relation on each nonempty
domain. This excludes IEEE floating-point equality where NaN can occur.
An abstract failure can require more values than a concrete type has.
For example, the claim that two out of three inputs must be equal has
five equality partitions and one failing partition, `[0, 1, 2]`. The
[focused test](../test-locked-templates.py) separately executes all eight
boolean triples successfully, then reproduces the failure with three
different integers. The receipt always records `execution: not_checked`.
