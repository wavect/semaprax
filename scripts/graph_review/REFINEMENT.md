# Arithmetic contract refinement

Use [refinement.py](refinement.py) to review one stable function across
two checked sources. A change can weaken the contract even if the body
always returns the same answer. The [measured example](../../docs/RATTLE-TWENTY-SEVENTH-REVIEW.md)
shows how to reproduce that case. You can also [start with one source](#find-two-answers-in-one-source)
when there is no reference contract.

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

## Review embedded SEMAPRAX in Rust

Use the trusted [inline tools](VERIFY-CONTRACTS.md#prove-semaprax-inside-a-rust-file)
and the Python and scratch setup above. Each Rust file must contain one
admitted pure scalar module. The checker expands helper calls and enables
word operations automatically. Do not mix Rust and standalone inputs.

```sh
review_inline() {
  "$PYTHON" -IB scripts/graph_review/refinement.py \
    --compiler "$SPX" --scratch "$SCRATCH" --root math.apply \
    --inline "$SEMAPRAX_INLINE" --builder "$SEMAPRAX_INLINE_BUILDER" "$@"
}
original=examples/calculator-rust/inline-functions/proved.rs
review_inline --rust-source "$original"
review_inline --rust-before "$original" --rust-after "$CANDIDATE_RS" \
  --same-return --require-unique > "$SCRATCH/comparison.json"
review_inline --rust-before "$original" --rust-after "$CANDIDATE_RS" \
  --same-return --require-unique --verify "$SCRATCH/comparison.json" --max-bytes 2048
```

For a breaking example, copy the original to a private candidate path.
Replace only the guarantee on `apply` with
`ensures (result >= 0 && result <= 42)`. Both bodies still prove.
The comparison exits 3 because the new contract permits more results
and loses uniqueness. The actual return is unchanged for every input.
Try a specific second result in that copy with
`review_inline --rust-source "$CANDIDATE_RS" --arg 200 --arg false --answer 32 --demonstrate`.
Only the private SEMAPRAX projection receives the witness edits.

Full and brief reports say `inline_semaprax_only`. Each original snapshot
binds the whole host in `rust_source` and the admitted bytes in `source`.
The full receipt also pins both executables and the preview code.
Changing a Rust comment invalidates replay. The evidence covers the
selected function and its dependencies. The checker neither runs Rust
nor verifies the caller, build scripts or linked bridge.

## Compare bitwise results

Add `--bitwise` to both paired invocations to select
`pure-bool-i64-bitwise.v1`. This admits the same signed
[word operations](BODY_PROOF.md#checked-bitwise-arithmetic) as the
standalone body checker. Add `--calls` to expand helpers as well.
The combined profile is `pure-bool-i64-calls-bitwise.v1`. Only actual
helper declarations appear in its dependency paths. A recursive call
inside a shift count still makes a reachable cycle. The receipt binds
the profile, checked graphs and tools. Use the same flags for replay.

For a [single source](#find-two-answers-in-one-source), `--source`
already expands calls. Add only `--bitwise` for the combined profile.
A hypothetical result can fail while computing a postcondition, even
when the real return is safe. An invalid shift count records a fault
with domain `semaprax.convert.v1`, code 1 and the responsible helper
when nested. Such an answer cannot witness ambiguity. The
[eight-byte comparison](../../docs/RATTLE-TWENTY-EIGHTH-REVIEW.md#eight-byte-words)
checks the same profile on both bodies of a private demonstration.

Consider a function that returns `i64_bit_and(x, 255)`. The
[Rattle byte-prefix review](../../docs/RATTLE-TWENTY-EIGHTH-REVIEW.md)
asks whether the contract determines one answer. A similar question
applies here. The guarantees `result >= 0` and `result <= 255`
accept every byte. They allow 1 even when x is zero. The guarantee
`result == i64_bit_and(x, 255)` selects exactly one answer.

| Change | Check | Expected finding |
| --- | --- | --- |
| Keep the exact guarantee and body | `--require-unique` | Compatible |
| Replace the exact guarantee by the range, keeping the body | `--require-unique` | Additional answers and ambiguity, with identical actual returns |
| Keep the range and replace x in the body by `i64_bit_xor(x, 1)` | `--same-return` | Changed return, with the same permitted answers |

The [live comparisons](test_refinement.py) exercise all three cases.
For each satisfiable query, a separate graph evaluator uses signed Python
integers to check both the original result and any proposed alternative.
The interpreter then runs the actual bodies at the witness inputs. Only
the graph evaluator substitutes a proposed answer. An unsatisfiable
query still depends on the solver and the checked graph translation.
The [concrete replay tests](test_refinement_replay.py) cover high bits,
argument faults, malformed calls and identity collisions.

## Follow helper calls

Add `--calls` to both paired invocations to select `pure-bool-i64-calls.v1`.
This profile uses the [call inventory and limits](CALL_PROOF.md#limits).
Select an ordinary, explicit persistent function. Its requirements, body
and guarantees can call direct helpers and concrete generic instances.
Only the selected root gets an independent result. A helper uses its own
actual return for its guarantees, including when a hypothetical root
result reaches a call in an outer guarantee.

Each snapshot lists reachable edges, shortest paths, concrete instances
and the first reachable cycle under deterministic traversal. This includes
both branches of a conditional. A reachable cycle makes the root incomplete.
Unrelated cycles do not affect it. Module inventory checks still apply.
The proof checks helpers at the inputs the root can send them. It makes
no assertion about their behavior at other inputs. Use [prove_calls.py](prove_calls.py)
to audit each declaration separately. For recursive proofs see
[scalar induction](INDUCTION.md).

## Review affine countdowns

Use `--affine` on standalone sources to select `pure-bool-i64-affine.v1`.
This includes direct calls and checked word operations. The
[example](exact-fold.spx) runs a fixed 12-million-step countdown with
a signed seed restricted to the 32-bit residue interval. Its wrapper
promises the exact low 32 bits of a multiplication and addition. Audit
that promise across the entire seed domain with the solver setup above.

```sh
review_fold() {
  "$PYTHON" -IB scripts/graph_review/refinement.py --compiler "$SPX" \
    --scratch "$SCRATCH" --affine --root folds.exact \
    --source "$PWD/scripts/graph_review/exact-fold.spx" "$@"
}
review_fold > "$SCRATCH/exact.json"
review_fold --verify "$SCRATCH/exact.json" --verdict --max-bytes 512
```

Each snapshot binds the [checked coefficients](FOLD-PROOF.md#why-the-formula-holds)
of reachable folds under `affine_folds`. Recognition requires a v15
graph, a fixed countdown, a proved seed bound and safe intermediates.
Every instantiation checks the actual arguments and the original
contracts. A cycle, unsupported loop or unproved bound cannot justify
a result. This profile excludes templates and Rust inputs.

For comparison use `--affine --before "$BEFORE" --after "$AFTER"`
with the same root. Each side derives its own coefficients.
`--same-return` checks whether a helper edit changes actual results.
`--require-unique` also rejects a candidate with multiple permitted
answers. For one source, `--demonstrate` can wrap a supported caller.
Wrapping the loop itself changes the recognized shape and is refused.

Replaying a concrete witness uses direct iteration with a 10,000-step
evaluation budget, then checks the actual return in the interpreter.
The summary cannot substitute for either check. Exhaustion leaves the
query unknown or a body obligation incomplete. A paired review needs a
replayed shared input even when comparing identical programs. Comparing
two 12-million-step runs can therefore be incomplete while a single
source proves unique without a witness. See the [focused regressions](test_refinement_folds.py).

## Find two answers in one source

Use the same absolute paths and environment as above. The single-source
mode includes call expansion automatically. It accepts no paired policy
flags. The [byte-count experiment](../../docs/RATTLE-TWENTY-EIGHTH-REVIEW.md)
supplies the example below. The first command searches across every
admitted input. The next two commands check and replay one particular
proposal, with a second implementation.

```sh
audit_count() {
  "$PYTHON" -I -B scripts/graph_review/refinement.py --compiler "$SPX" \
    --scratch "$SCRATCH" --source "$SOURCE" --root counts.match "$@"
}
audit_count --max-bytes 1024
audit_count --arg 0 --arg 256 --answer 0 --demonstrate > "$SCRATCH/example.json"
audit_count --arg 0 --arg 256 --answer 0 --demonstrate \
  --verify "$SCRATCH/example.json" --max-bytes 1024
```

All three calls exit 3 on the loose contract. Use one `--arg` per
parameter in order, then `--answer` for the alternative. Use lower-case
Booleans or canonical decimal signed 64-bit integers. For a nullary
function supply just `--answer`. The checked graph and solver must agree
on the proposal. The interpreter checks the real return or rejecting
guard. A failing nested call records its function stack, sites, phase
and responsible clause if applicable.

| Exit | Single-source verdict |
| --- | --- |
| 0 | `unique` after a successful body proof and an unrestricted search that ruled out a second answer |
| 2 | Refusal, including invalid options, replay disagreement, insufficient space or an unverified requested demonstration |
| 3 | `ambiguous` with a verified alternative, or `refuted` for a body counterexample |
| 4 | `not_a_witness` if the proposed input is excluded, the answer is rejected or the answer equals the real return. `incomplete` if an obligation stays open |

An explicit example can establish ambiguity. A failed example says
nothing about other inputs or results. The full
`semaprax.result-ambiguity.v1` receipt binds the request and all tool and
source identities. Its `semaprax.result-ambiguity-brief.v1` projection
retains the complete example and check when present, with the full
digest and any second source digest. It refuses to truncate an example.

After a successful body proof, an unrestricted single-source search
can still return unknown. The checker then asks direct SMT whether two
independent answers on the same admitted input can both satisfy the
ordered guarantees. This query uses a fresh solver with the same limits.
An unsatisfiable result proves uniqueness because the body already
supplies a permitted answer. The receipt records
`recovered_from: independent_results`. A satisfiable pair without a
replayed alternative, or an unknown answer, leaves the result incomplete.
Explicit proposals never use this fallback. The
[request reducer](../../examples/request-web/README.md) exercises the retry.

### Demonstrate the alternative

`--demonstrate` works with automatic search or a specified answer. On
ambiguity, the tool wraps the original body in a conditional in a private
copy. The supported layout uses ASCII function and parameter names and a scalar
function header without quoted strings, slash characters or braces. The trusted
compiler outline binds the selected function span to the source digest, so
compact formatting and consistently LF or CRLF source are supported. Mixed
line endings and unsupported headers fail closed. Omit the option for graph-only substitution with
ordinary interpreter replay of the original implementation.

The compiler checks the private module. The checker compares all normalized
callables, allowing only the selected body and its derived cleanup plan to
change. It repeats the body proof, rules out changed returns outside the
specified tuple and interprets the new body at that tuple. Full evidence
includes two insertions expressed as byte offsets into the original source.
Apply them in descending offset order to reconstruct the private bytes.
No candidate is published or used as a repair.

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
hypothetical answer and distinguishes false predicates from arithmetic
and conversion faults. The original interpreter runs the real bodies once per distinct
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

## Request only a verdict

Add `--verdict` to any comparison or single-source audit. Both include
the root, profile, status, authority and SHA-256 digest of the complete
receipt in `full`. Rust inputs retain `scope: inline_semaprax_only`.

- `semaprax.contract-refinement-verdict.v1` keeps each proof status,
  policy, violations and the names of all unknown queries. A confirmed
  break can coexist with an unanswered query. An empty `unknown` list
  can also mean the proofs blocked comparison. Check `status` first.
- `semaprax.result-ambiguity-verdict.v1` keeps the proof and query
  statuses, whether a specific example was proposed and whether a second
  implementation was requested and proved. A null query means the body
  proof blocked the search.

The checker still performs all proofs and witness checks. A verdict
omits examples, source, detailed obligations and observations. Keep the
original receipt for replay. With `--verify` the full bytes must match
before projection. A byte budget that cannot hold the verdict gives
exit 2 and no JSON. Other exits are unchanged.

For the [weakened Rust status example](#review-embedded-semaprax-in-rust),
replay the same comparison with a smaller response. Expect exit 3.

```sh
review_inline --rust-before "$original" --rust-after "$CANDIDATE_RS" \
  --same-return --require-unique --verify "$SCRATCH/comparison.json" \
  --verdict --max-bytes 512
```

| Local output for #3652 | Bytes | o200k_base tokens |
| --- | ---: | ---: |
| Full receipt | 12,261 | 4,846 |
| Verified brief with all witnesses | 1,631 | 464 |
| Verified verdict | 445 | 135 |

Counts include the final newline. Both projections bound the same full
digest, `36f7a2452c536a03b90b78ee362cba9af3e201ab052882258f82c2c5fead24bc`.
Token counts can vary with tool digests. These numbers measure response
size only. Replay still reads the entire receipt.
