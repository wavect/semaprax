# Semantic Package Report v2

Status: implemented bounded source-authenticated report; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
Audience: package tooling authors and compiler contributors.

Semantic Package Report v2 is a deterministic, authority-free input to offline
compatibility analysis. V1 APIs and bytes remain unchanged.

## Authenticated subject and replay

The envelope embeds the exact bounded canonical `.spx` source under
`semaprax.canonical-source.v1`. Verification rejects non-canonical source,
runs the ordinary source verifier, resolves validated HIR, reconstructs the
complete payload, regenerates the wrapper, and exact-compares all submitted
bytes. A digest-only or self-consistently re-minted semantic payload cannot
pass unless it is the deterministic projection of the embedded source.

The payload carries:

- stable function identity, positional parameters and result, recursive type
  trees, and exact ownership modes;
- canonical effect identities;
- requires/ensures facts normalized without revision-scoped expression IDs or
  display names. Places are rooted only in stable function identity plus a
  parameter position or result slot; contracts needing local/pattern identity
  make the whole export explicitly unproven;
- the reachable source-defined nominal closure, including stable type,
  field/case/drop identities and generic structure; missing definitions stay
  explicit in `unproven_types`;
- a closed target state: `available` requires a bounded successful production
  projection, `unavailable` requires positive proof from the closed source
  export inventory, and projection rejection/overflow is `unproven`.

### Source-only byte views

A checked [inline byte view](INLINE-BYTE-VIEWS-V1.md#import-a-helper)
is projected at its call sites. Its row in `unproven_exports` describes
the source relationship while excluding it from executable exports.

```json
{"stable_id":"acme.bytes.pick","name":"view_pick","reason":"inline_byte_view","arity":2,"input":1,"range":null}
```

A [dynamic window](INLINE-BYTE-VIEWS-V1.md#return-a-window-at-caller-provided-offsets)
uses a borrowed slice followed by two `usize` values. It has `arity` 3,
`input` 0 and `"range":[{"parameter":1},{"parameter":2}]`. These are
zero-based signature positions. Replay checks the source declaration,
including both positions, before the consumer uses the report. An exact
forwarding helper has its own stable ID and the same three positions.
[The locked window cases](../tests/project/returned_view_windows.rs)
exercise the relationship after import.

For the other forms all inputs are immutable borrowed byte slices. `input` is the zero-based
position that supplies the result. `range` is `null` for the whole input
or a pair of literal start and exclusive end offsets in bytes, relative
to that input. For a [suffix](INLINE-BYTE-VIEWS-V1.md#strip-a-fixed-header)
the end is the string `"byte_len"`, as in `"range":[2,"byte_len"]`.
It denotes the length of the selected input view, which may itself
be a window. Execution still checks the bounds.

A helper that takes a [range of a forwarded
result](INLINE-BYTE-VIEWS-V1.md#take-a-range-of-a-forwarded-result) can
resolve to several range steps. Its row carries `ranges` in place of
`range`.

```json
{"stable_id":"acme.packet.field","name":"view_field","reason":"inline_byte_view","arity":2,"input":1,"ranges":[[2,8],[1,3]]}
```

`ranges` lists 2 to 16 pairs in evaluation order. The first pair is
relative to the selected input and each later pair is relative to the
preceding view. The report keeps the chain unflattened because execution
checks every step. Rows with zero or one step keep the `range` form
above. Replay recomputes the whole chain from source, so an edited,
reordered or flattened `ranges` value fails like an edited `range`.

The report and the call projection use the same definition of the result
origin. [Replay cases](../tests/project/view_report.rs) change the selected
input in source, then separately edit the claimed input and range in a
report. Recomputing a digest cannot make edited facts match the original
source. A scalar package interface still refuses unproven exports.
A joined Project checks the provider body together with each caller.

## Bounds and authority

Source is capped at 1 MiB, functions at 1,024, contract depth at 48,
contract nodes at 65,536, and reachable types at 1,024. Native and Wasm target
projections each have an independent 16 MiB sink budget. Report construction
has a separate exact cumulative 64 MiB rendered/intermediate String-byte
budget, while the
requested final envelope limit remains independently enforced up to 16 MiB.
JSON strings use the repository's budgeted escaping sink; report formatting,
joins, contract facts, type facts, digests, payload, and wrapper share the
cumulative String budget. The source revision is one fixed-size digest String
derived directly from the already bounded canonical subject before that
render budget; target artifacts use their separate projection budgets.
Non-string parser/HIR/container allocations are not
described as metered by that budget: the 1 MiB source cap bounds parsing,
ordinary verification, and HIR resolution; the function cap is enforced
immediately after parsing; contract-node/depth and reachable-type cardinalities
bound only the subsequent report projection collections.

V2 grants no registry, resolver, fetch, build-script, compilation, linking,
signature, provenance, policy, cache, mutation, publication, or target
execution authority. `available` records only deterministic compiler
projection. Contract facts are structural identities, not implication proofs.
Compatibility classification is intentionally not part of this stage.

### Native projection cost

Package v2 reuses the resolved subject it just checked. Native generation
runs complete staged validation and retains a receipt tied to that immutable
program. As on the Wasm path, cleanup replay has its own existing scratch
and work bounds. The native sink still charges intermediate emission work
and output against 16 MiB. The emitter retains source contract labels and
checks the import boundary. Raw HIR callers retain their original validation
accounting. A target that previously reported `projection_limit_exceeded`
may now report `available`. Regenerate affected beta reports and dependent
locks from approved source because replay compares the exact envelope.

The [focused comparison](../tests/offline_package/native_projection.rs)
uses a balanced table of signed little-endian words. Both paths start with
the same parsed program and resolved HIR. The previous path also resolves
it again during emission. Each row is one local macOS development-build
observation with `unstable-workflow-profiling`. Times include checking the
returned C against an independently emitted reference.

| Words | Reference C bytes | Previous sink charge | Staged sink charge | Previous ms | Staged ms |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 42,169 | 11,992,043 | 128,228 | 32.31 | 15.64 |
| 16 | 45,429 | 12,978,118 | 143,922 | 37.96 | 18.68 |
| 32 | 56,496 | 16,775,178 before refusal | 174,627 | 50.94 | 30.19 |
| 64 | 76,189 | 16,773,847 before refusal | 232,545 | 79.88 | 51.76 |

A refused projection has no C result. Charges measure cumulative work on
the sink, excluding the separate replay ledger. They do not measure peak
memory. Every successful projection matched the reference bytes. The
32-word case succeeded at exactly 174,627 charged bytes and refused one
byte below. The [package test](../scripts/test-package-publish.py) checks
each of the 256 positions and both invalid indexes through an installed
consumer on the interpreter, native code and Web.

## Evidence state

Focused evidence is authored for source-bound replay, source/semantic
self-consistent outer re-mint rejection, contract display-rename stability,
closed ternary target states including forced projection overflow, exact/+1
limit helpers, malformed/duplicate/extra wire members, non-canonical source,
and preservation of the v1 golden envelope. The implemented release regression corpus is HOSTED GREEN; broader
integration evidence remains required before any completion or hosted
promotion claim.
