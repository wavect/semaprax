# Cross-project follow-up XXII

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous file theorem](COMPARISON-TWENTY-FIRST-FOLLOW-UP.md)
only applied when the scalar writer succeeded. A writer that always
refused could satisfy such a theorem. The new
[resource theorem](../proofs/kernel-stack/total/Complete.lean)
constructs the exact file from source admission and five numeric checks.
With a checked call rank, it also proves eventual agreement between
source and file execution, including the arithmetic fault code.

## Evidence on the production corpus

| Check | Observed |
| --- | ---: |
| Generated images within all bounds at writer fuel 256 | 18/18 |
| Complete production Wasm files equal to the projection | 18/18 |
| Bytes compared, including all headers and length prefixes | 5,268 |
| Smallest and largest file in bytes | 268 and 345 |
| Programs with checked call ranks | 17/18 |
| Audited declarations in the [receipt](../proofs/kernel-stack/total/receipt.json) | 213 |

The [focused replay](../proofs/kernel-stack/total/README.md) rebuilt the
modules twice and reproduced the receipt exactly. The inventory includes
132 inherited declarations, 28 new shared declarations and 53 concrete
ones. All depend on at most `propext`, `Classical.choice` and `Quot.sound`.
Five driver tests covered inventory changes, tool and parent drift, stale
evidence and exact case coverage.

## What changed

- #2839–#2842 establish instruction typing, checker fuel, reserved slot
  separation, and acceptance of all generated bodies and the reset wrapper.
- #2843–#2845 show that the writer can represent every selected operation,
  local and section under the explicit resource bounds.
- #2846 joins these results to the independent file reader and execution
  proof. The storage projection has no authority to release bytes.

The bounds are conservative. The recursive countdown has a file proof
but no decreasing function rank. The source of the universal theorem is
the admitted indexed scalar table. The correspondence to the Rust
compiler is checked per artifact. General parser and compiler refinement,
native targets, ownership and memory operations, runtime imports and
engine conformance remain separate obligations in #2528.
