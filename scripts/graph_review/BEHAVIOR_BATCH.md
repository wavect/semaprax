# Check alternative bodies against a fixed baseline

Use this profile for optimizations that must preserve the observable result
of each admitted scalar function. An [ordinary batch](BATCH.md) can clear
both `0` and `1` under `ensures result >= 0`. For the same contract the
[strength analysis](strength_preview.py) can establish ambiguity, without
saying whether an implementation actually changed. This profile compares
the checked bodies themselves.

Use the [body proof environment](BODY_PROOF.md), absolute paths to a trusted
compiler and standalone files, and a private scratch directory.

```sh
fixed_alternatives() {
  "$PYTHON" -I -B scripts/graph_review/behavior_batch.py \
    --compiler "$SPX" --before "$BASE" --scratch "$SCRATCH" \
    --after "$FIRST" --after "$SECOND" "$@"
}
fixed_alternatives > "$SCRATCH/fixed.json"
fixed_alternatives --verify "$SCRATCH/fixed.json" --compact --max-bytes 512
```

A refuted candidate yields useful output even though the command exits 3.
Read all decisions in input order. The profile first runs the ordinary
batch. It independently regenerates and checks the graph against each
distinct preview, including disconnected helpers. A change to a declaration requires review, even a compatible strengthening.
A changed body includes its derived scalar cleanup graph when neither plan
has owned parameters, slots or finalization actions. Arithmetic can introduce
failure edges there. The body proof must still establish safety. Both full
plans remain bound by the graph digests.
Added and removed IDs and changes to other declarations or module metadata
also prevent clearance. The fixed specification here is a checked graph
projection. The graph revision itself can change.

With the specification fixed, the [scalar behavior query](BEHAVIOR_PREVIEW.md)
compares every changed, proved function on its admitted domain. It checks
domain intersection before searching for unequal results. A difference
must be reproduced by the interpreter on each source, with the original
source digest, revision, function ID, typed arguments and predicted result.
A disagreement refuses the entire report. An unchanged body needs no query.
The original preview's refusals, refutations and review decisions remain
binding. A refutation can supersede review.

| Exit | Decision |
| --- | --- |
| 0 | All proposals clear the ordinary batch and fixed specification checks. No changed body has a demonstrated difference or open comparison. |
| 2 | Refusal, including stale evidence, source drift, interpreter disagreement or an exceeded limit. No partial output. |
| 3 | At least one proposal is refuted by the preview or by an observed result difference. |
| 4 | At least one proposal needs review and none is refuted. Review includes unknowns, unsupported comparisons and changes to the specification. |

The full receipt embeds the ordinary `batch`. Each `batch.rows` report
index also indexes `assessments`. Each assessment records the non-body
changes in `specification`, a separate `metadata_changed` flag, per-function
`comparisons`, status and reason. A single assessment can serve duplicate
proposals. The `decisions`, `reasons` and `reason_kinds` vectors preserve
every input position. Each reason is the first explaining function ID
when available or `null`. The kind gives the cause even without a function
ID. It is one of `none`, `preview`, `specification`, `module_metadata`,
`unknown` or `difference`. A review caused solely by changed module metadata
has a null ID and kind `module_metadata`. The compact view retains all three
vectors and a digest of the full
receipt. Only a full receipt works with `--verify`, which regenerates
ordinary pairs cold, including repeats, and recomputes all distinct
assessments before comparing canonical bytes.

The [batch limits](BATCH.md) still apply. The expanded receipt must also fit
4 MiB. Both output modes enforce the selected byte budget without truncation.
This local comparison trusts the compiler, interpreter, scalar lowering,
solver and tools. Endpoint checks require steady files and cannot detect a
change restored between reads. It neither judges whether the baseline was
correct nor proves machine-code behavior. It never writes a proposal or
authorizes publication.
