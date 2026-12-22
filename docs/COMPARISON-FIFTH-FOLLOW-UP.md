# Cross-project follow-up V

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

This report describes [the original run](https://github.com/wavect/semaprax/tree/c055c5391fbaf8c514b916333566dcb288888734).
The [next follow-up](COMPARISON-SIXTH-FOLLOW-UP.md) adds compiler support
for direct flat Copy record results. The current projection helper checks
both its input and output and no longer expects a rejected input.

This follow-up checks four gaps from earlier comparisons using the local
SEMAPRAX toolchain. The measurements below are correctness checks. They
do not establish a speed or token advantage over another language.

## Direct Copy variants and record projections · #2678–#2680

The earlier [AILANG analysis](AILANG-TWENTY-FOURTH-REVIEW.md#admission-boundaries)
overstated the restriction on returning aggregates from a match. The
[verifier](../src/source_verify/diagnostics.rs) accepts by-value Copy
variants in its supported profile. In the [input](../benchmarks/cross-language-v1/ailang/ifc/direct.spx.in)
only the two ordinary record constructors in `direct.record` receive
`SPX-T258`. The two variant-valued functions need no changes.

The [read-only helper](../scripts/graph_review/transpose_record.rs) accepts
one canonical, comment-free standalone module of up to 65,536 bytes on stdin
and an explicit function ID. It requires exactly one `SPX-T258` at each
arm result and no other verifier diagnostics. The function must be a
monomorphic, effect-free tail match with no local statements, contracts,
session or yields clauses. Its input is a by-value parameter of a flat
variant with 2–8 cases. Other parameters and all payloads are `i64` or
`bool`. The result is a record of 1–8 scalar fields without invariants.
The helper requires declaration order in all 2–8 constructors.

For each field it copies the original arm order, guards and bindings, then
selects just that field. Reading the same immutable input and repeating a
literal, variable or scalar comparison cannot introduce a call, mutation
or arithmetic failure. Constructor values must be literals or variables.
The helper refuses unsupported shapes, reordered fields, unrelated errors
and source that would lose comments. It prints only the rechecked,
canonical [candidate](../benchmarks/cross-language-v1/ailang/ifc/direct.spx)
after HIR resolution, validation and graph generation. Refusal exits 2
with empty stdout. Conversion can increase source size and execution work.

The [focused tests](../scripts/graph_review/test_direct_match.py) check
the exact graph and linked source and result paths. The two control inputs
are the input tag and the guard. The payload contributes data only.

| Selection | Output tag or flag | Output value |
| --- | --- | --- |
| Different constructors | Both controls | Both controls and payload |
| Same constructor | No dependencies | Both controls and payload |
| Converted record | Both controls | Both controls and payload |

A deny-all policy must expose exactly these routes. Allowing those routes
must clear all violations. For execution, eight signed values including
both extrema cross all four combinations of presence and guard. Each row
checks the expected result and rejects a wrong payload and a wrong flag.
The interpreter, native executable and Node running the web build each
passed 96 assertions on the same standalone module. No project signature
or public aggregate export was added. Project v1 refused these function
boundaries with `SPX-G174`. [#2541](https://github.com/wavect/semaprax/issues/2541)
remains open for direct compiler support for ordinary record results.

Use absolute paths to a matching CLI and private dependency directory,
the two matching rlibs, and an existing private scratch directory. From
the checkout root, run these steps in order.

```sh
export SPX SEMAPRAX_AUDIT_SCRATCH
export SPX_TRANSPOSE="$SEMAPRAX_AUDIT_SCRATCH/transpose"
export SPX_LINKED_HIR="$SEMAPRAX_AUDIT_SCRATCH/linked_hir"
rustc --edition=2021 -L "dependency=$DEPS" --extern "semaprax=$SEMAPRAX_RLIB" \
  scripts/graph_review/transpose_record.rs -o "$SPX_TRANSPOSE"
rustc --edition=2021 -L "dependency=$DEPS" --extern "semaprax=$SEMAPRAX_RLIB" \
  --extern "serde_json=$SERDE_JSON_RLIB" scripts/graph_review/linked_hir.rs -o "$SPX_LINKED_HIR"
"$SPX_TRANSPOSE" direct.record < benchmarks/cross-language-v1/ailang/ifc/direct.spx.in
(cd scripts/graph_review && python3 -B -m unittest test_direct_match -v)
```

## Substring positions · #2674–#2675

The [AiLangCore text review](AILANGCORE-TEXT-REVIEW.md) covered scalar
positions. The [cursor Project](../examples/unicode-cursor-project/README.md)
now finds a contiguous multi-scalar delimiter from a scalar ordinal.
For example, searching for `é🙂` in `Aé🙂éé` returns 1. The empty
needle matches at any valid boundary, including the end. There is no
normalization. A 257-byte needle returns `-3` even with a malformed
haystack. Otherwise malformed bytes in either slice return `-2` even
after an early hit. A miss or invalid start returns `-1`. The 256-byte
needle limit bounds comparison work at each valid candidate start.

`node examples/unicode-cursor-project/verify.mjs` with `SPX` and `TMPDIR`
set checked the Project, generated nine interpreter and native examples
from an independent JavaScript oracle and exercised the web build.
The entire cursor suite recorded 2,583 Wasm observations across ten valid
and 137 malformed inputs, plus 35 host requests. These totals include
the existing operations. The query host limits input and combined work
independently of the source API.

## Diagnostics during editing · #2676–#2677

The [Intent comparison](INTENT-EDITOR-REVIEW.md) showed that a name error
could hide useful advice. The [opt-in editor path](../scripts/editor_lsp/README.md#optional-parse-only-advisory)
uses the real parser on rejected standalone buffers. It reports discarded
decimal integer and Boolean literals in complete statements, including
nested blocks of top-level functions. It preserves compiler errors and
provides no checked lint evidence or automated edits. Malformed syntax
produces no advisory. The helper is explicitly trusted. Identity checks
detect ordinary replacement, without guaranteeing isolation from hostile
local processes.

With the helper built as documented, set `SPX_PARSE_ADVISORY` to its
absolute path. With `SPX` and `TMPDIR` set, the following 26 tests cover the
live client, initial launch, helper transport, resident diagnostics and
interactive edits.

```sh
for suite in parse_advisory launch resident_lint interactive
do
  python3 -B -m unittest discover -s scripts/editor_lsp -p "test_$suite.py" -v || exit 1
done
```

## Linked Darwin arm64 selections · #2672–#2673

The [previous selection study](COMPARISON-FOURTH-FOLLOW-UP.md) checked
freshly linked wrappers against the source graph. The [new Lean replay](../proofs/darwin-select/SEQUENCE.md)
also checks every extracted word and the returned X0 for all 64-bit
input pairs against four separately written specifications. The threshold
example specifically checks why an unsigned comparison can be correct
inside a signed decision. The replay also runs 64 physical boundary pairs
per wrapper on this host. A second fresh run reproduced the same
[receipt](../proofs/darwin-select/sequence.json). Reversing the expected
minimum's branches caused Lean to reject the generated theorem.

The general induction proves correspondence between two models of the
supported instructions, including refusal. It relies on Lean native
evaluation for seven named bit-vector axioms, alongside the standard
axioms recorded in the [inventory](../proofs/darwin-select/Sequence.axioms).
The hand-written formulas and ISA model, extraction and source binding
remain trust assumptions. General compiler correctness across all programs,
runtimes and targets remains open in [#2528](https://github.com/wavect/semaprax/issues/2528).
