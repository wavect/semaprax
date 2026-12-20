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
