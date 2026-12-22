# Independent word and sequence correspondence

`Sequence.lean` defines an independent closed decoder for the selection
validator's supported CMP register/immediate, MOVZ-W, CSEL/CSINC and RET words.
It models register 31 as zero, uninitialized reads as refusal and writes only
to the admitted caller-saved destinations. The reference condition model uses
subtraction's carry and signed overflow. The simplified model uses signed and
unsigned comparisons. Lean checks the condition equivalence, then the step and
arbitrary finite instruction-sequence equivalence by induction. Both models
retain the same refusal behavior and observe X0 on return. This theorem
covers the abstract instruction semantics and all register values.

The separate replay first runs `replay.py` on freshly built artifacts. It then
generates Lean assertions containing the **actual extracted word lists** and
the Python decoder's corresponding instructions. Lean independently decodes
those lists and checks exact agreement, plus refusal of missing or extra returns
and an unknown word. It also checks that the simplified model executes each
list without uninitialized reads for arbitrary X0/X1. For the four default
fixtures, Lean proves the exact returned word against a second, hand-written
specification keyed by source SHA-256. For example, the bucket wrapper
uses an unsigned inner comparison. The signed outer comparison selects the
first bucket for every negative input. The `bucket` lemma establishes that
the two tests together implement the signed source expression.

The default run refuses any missing or changed specification. With explicit
`--source` arguments, a null entry in `return_specifications` means the file
has no hand-written specification. It receives the general theorem, fresh
decode and executable checks and the separate Z3 translation validation.
The [local replay](sequence.json) includes the four specifications.

Use Lean 4.34.0 and the same private compiler helper and absolute paths as
the [main replay](README.md).

```sh
"$PY" -I -B proofs/darwin-select/sequence_replay.py \
  --helper "$SCRATCH/select-emit" --clang "$CLANG" --lean "$LEAN" \
  --scratch "$SCRATCH" > "$SCRATCH/select-sequence.json"
"$PY" -I -B proofs/darwin-select/sequence_replay.py \
  --helper "$SCRATCH/select-emit" --clang "$CLANG" --lean "$LEAN" \
  --scratch "$SCRATCH" --verify "$SCRATCH/select-sequence.json"
```

Optional repeatable `--source` and `--verify` have the same meaning as in the
original replay. The report binds the fresh receipt, Lean model, bridge, Lean
binary and generated Lean source by digest. `Sequence.axioms` pins the exact
reported axiom inventory of the shared lemmas. Any drift fails closed. Lean's `bv_decide` here uses
native evaluation, whose named axioms are included in that inventory. Trust
therefore includes Lean's native evaluation as well as the independently written
ISA model, hand-written source formulas, Python-to-Lean binding, checked
graph interpretation, Z3, ABI and loader. The theorem does not prove that the handwritten ISA model matches
physical hardware, that Python's graph translator is sound, or that production
machine code outside this fragment is correct.
