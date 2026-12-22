# Cross-project follow-up XX

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The later [direct model trial](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/compact/direct/README.md)
addresses the generation question left open by the offline packet
comparison below. It includes a fresh AILANG file control.

Two previous comparisons left concrete questions. Could the proof
construct the Wasm instructions from source without relying on a
candidate layout? Could the four-file exercise preserve complete
declarations and still use fewer transfer tokens than the saved AILANG
answers?

## Constructing instructions from a typed program · #2822–#2825

The [previous proof](COMPARISON-NINETEENTH-FOLLOW-UP.md) assumed
a relation between the source and a decoded image and a finite source
evaluation. Both had to be supplied. The
[new theorem](../proofs/kernel-stack/core/Total.lean) starts with
two checks on a Kernel-0 table and its entry.

- [Source admission](../proofs/kernel-stack/core/Admission.lean)
  checks every function, including unused declarations. It requires a
  nullary integer entry, well-typed argument lists and signed 64-bit
  literals, even in dead code. Lean proves equivalence to these rules.
- A [rank vector](../proofs/kernel-stack/core/Budget.lean) must decrease
  on every syntactic call edge. The entry rank must be below 256.
  A rank of 255 permits 256 live frames including the entry itself.
  A skipped call still counts.

[Finite evaluation](../proofs/kernel-stack/core/Finite.lean) follows
from the decreasing rank and typing. For example, a division fault in
the first argument ends evaluation before the next argument runs.
The proof also covers arbitrary representable inputs to other functions.

The [instruction generator](../proofs/kernel-stack/core/Allocate.lean)
allocates locals after the parameters and return slot. Each initializer
gets its storage before its binding, so a nested initializer cannot
overwrite a live variable. The [selection proof](../proofs/kernel-stack/core/Selection.lean)
covers all twelve expression forms and argument lists.
[Table construction](../proofs/kernel-stack/core/Build.lean) produces
signatures, local types, framed bodies, adjusted call indices and a
wrapper that resets the global depth.

For every table passing both checks, Lean derives a finite source
evaluation and source reduction to a value or fault. It proves the
constructed export eventually returns the matching integer or exact
arithmetic failure for every incoming depth. The bound is existential.
The proof never reads a measured result, fuel observation or layout
witness.

## Testing production files · #2826

The [validator](../proofs/kernel-stack/replay.py) now checks the
independently decoded file against the generated image. This is in
addition to the original source rendering, encoder, layout and runtime
checks. The [mutation test](../proofs/kernel-stack/test_replay.py)
changes 77 to 78 in an unselected arm. The runtime still returns 42
with identical depth and imports. Both structural checks reject the
changed file, even with the encoder and renderer omitted.

The [version 4 receipt](../proofs/kernel-stack/receipt.json) covers
18 modules, 37 source functions and 36 ordered imports. All 18 passed
image comparison. The 17 ranked modules also acquired an automatic
source-to-file proof. Recursive `countdown` retains the concrete
certificate and structural simulation. A decreasing rank cannot justify
its self-call. The stronger proof leaves the recorded ten returns and
eight arithmetic failures unchanged.

The audit checks 304 declarations. The replay runs three groups of
six files in sequence so each Lean process can release its reduction
caches. It checks the general proofs in every group, preserves the
original case numbers and rejects discrepancies between their shared
axiom inventories. The [focused tests](../proofs/kernel-stack/test_replay.py)
cover a shifted case index and an altered shared inventory.

[Production correctness](https://github.com/wavect/semaprax/issues/2528)
remains open. The construction begins at indexed scalar source and ends
at a modeled instruction image. The Rust compiler still has to match
that image on each file. The theorem does not establish parser fidelity,
encoding for every possible image, engine and import conformance,
general recursion, memory, ownership, effects or native code correctness.

## Full submissions without task templates · #2827–#2828

The [original exercise](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/README.md)
can reconstruct a candidate from an expression by supplying the
declarations and helper locally. That makes expressions cheap, but
doesn't measure how much it costs to transfer complete declarations.
The [new packet](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/compact/README.md)
preserves every module, ID, function, parameter name and body.
A version tag specifies the common signed 64-bit signature grammar.
It carries the helper for `compose`. No per-task code is needed to
decode the files. The CLI then checks all four projects before
returning any of them.

| Two saved answers per format | UTF-8 bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| SEMAPRAX full JSON | 2,005 | 716 | 716 |
| AILANG full JSON | 1,522 | 517 | 517 |
| SEMAPRAX packets | 1,391 | 448 | 450 |

The [measurement](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/compact/results.json)
binds both banks to the original Haiku and Sonnet trial, including the
successful AILANG evaluator and strict VM stages. All eight SEMAPRAX
files recovered byte for byte and passed 320 inputs. Five refusals
produced empty stdout. The packet saved 37.2–37.4% of answer tokens
against raw SEMAPRAX and 13.0–13.3% against raw AILANG.

Only SEMAPRAX received a compact encoding. Canonical SEMAPRAX files
are still larger on this sample. The codec covers a single module name
across independent files, scalar signatures and single-line ASCII
bodies. The replay measures offline answer transfer. It adds no new
paid generations or AILANG executions and cannot establish model
success rates, provider costs or a general language ranking.
