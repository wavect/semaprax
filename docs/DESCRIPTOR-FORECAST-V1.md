# Descriptor buffer bounds for workspace forecasts

Status: Implementation notes for the workspace forecast.

Audience: Compiler developers reviewing descriptor allocation bounds.

[Issue #3255](https://github.com/wavect/semaprax/issues/3255) concerns one
term in the [workspace HIR estimate](WORKSPACE-SEMANTIC-GRAPH-V1.md).
The [bound](../src/workspace_graph/expected_projection/descriptor_bound.rs)
prices **one** descriptor text buffer. Keep the existing eight buffers and
[64-copy factor](../src/workspace_graph.rs) in both forecasts. For the original covered
tier the term is `8 × 4096 × 64 = 2,097,152` bytes. Its fallback is
`8 × 16384 × 64 = 8,388,608`. The difference is an admission estimate.
It measures neither elapsed time nor resident memory.

## Preconditions

The caller must identify the actual intrinsic, its explicit nominal element
and its literal selector at that operation's argument position. It must
uniquely bind the element to the authored record in the current source
environment, including any import, and establish that the charged occurrence
is covered. An unproved binding, shadow, substitution, duplicate or omitted
occurrence gets no discount. A retained wire cannot justify a lower price.
The ordinary verifier, independent replay and all live charges still apply.

The local predicate admits invariant-free monomorphic records of one to eight
fields with distinct explicit, nonempty record and field identities of at most
64 UTF-8 bytes each. Record and field names use the single-field ASCII grammar
and have at most 256 bytes. Field names are unique. Fields are flat Copy
scalars or owned String or Bytes leaves. The source Copy or owned-leaf
predicate must agree. These restrictions exclude rows inside rows.

A [sort](../src/vec_ops/sort_keys.rs) selector is at most 1,024 bytes.
Each comma-separated item names a distinct field and ends in `:asc` or
`:desc`. [Uniqueness](../src/vec_ops/field_unique.rs) requires one text or
non-floating scalar key and excludes the legacy three-field, two-Bytes
carrier. [Update](../src/vec_ops/field_update.rs) requires an owned-leaf
record and a Copy scalar field. A malformed selector falls back in full.
All checks borrow the inputs. The largest growing census is an eight-bit set
of field positions. Membership checks compare at most eight names per item,
with rejection by the ninth item. No descriptor is built during pricing.

## Wire arithmetic

Let `P(n) = digits10(n) + 1 + n` for the decimal count, colon and raw bytes.
All lengths below count bytes. Arbitrary delimiters and NUL in an identity
occupy their original bytes. There is no JSON escaping or hex expansion in
these wire parts.

| Allocation or wire | Maximum bytes | Derivation |
| --- | ---: | --- |
| [Zero-argument nominal](../src/hir/nodes.rs) | 78 | `nominal:` + `P(64)` + `:0:` |
| Layout reservation | 717 | `P(12) + P(78) + 21 + 8 × (P(64) + P(6))` |
| Sort identity | 1,368 | `20 + P(78) + P(717) + 2 + 8 × (P(64) + 1)` |
| Unique or update identity | 894 | `25 + P(78) + P(717) + P(64)` |
| Single-field selector converted to sort | 260 | `256 + len(":asc")` |

The longest family is `owned-record`, the longest admitted field key is
`string`, and the capacity reservation allows twenty decimal digits for a
`u64` plus a colon. Sort reserves one count digit and a colon, then one
direction byte per key. The field rows use the longer update prefix. Both
single-field operations first build a one-key ascending sort descriptor.
The table includes that intermediate under the full sort bound.

## Construction, replay and copies

The layout and identity encoders request the computed capacities up front.
For incremental string writes the current Rust byte-vector implementation
grows to the largest of the required length, twice the previous capacity
and the minimum allocation of eight bytes. At a growth the old capacity is
less than the new required length. Thus each request for a nonempty string
of final length at most `L` is bounded by `max(8, 2 × L)`. This includes the
[budgeted formatting writer](../src/bounded_output.rs) starting empty.
Ordinary Rust formatting of the nominal has a fixed literal part shorter
than the bound even when doubled as an initial estimate. This argument
concerns requested capacities on the supported toolchain. Revisit it if
the growth policy or encoding changes.

The sort decoder borrows its parts, checks canonical counts and rejects
duplicate wire keys before reconstruction. A stale selection could mention
**all** the distinct field names before replay notices that its reconstructed
selector exceeds 1,024 bytes. The local predicate requires
`sum(name.len() + 6) ≤ 2048` over the entire record. Allowing one comma and
`:desc` per field, less the first comma, gives at most 2,047 bytes.
Even a failed lookup halfway through builds only a prefix. A growing
selector therefore requests at most 4,094 bytes. A field decoder borrows
one key and looks it up before re-derivation. Both paths recompute the
expected descriptor from the index. The test-only owned decoders are not
the production replay path. Untrusted incoming wire lengths and their
canonical re-encoding charges retain the 16,384-byte limit, independent of
the source estimate.

After comparison, shrinking a verified string cannot increase its capacity.
Cloning its text needs only the logical length. An identity retained by
[DeclarationId](../src/hir/ids.rs) has exact-length shared backing, including
two counters and alignment padding. The predicate checks that layout at
1,368 bytes using the production layout calculator. Clones share that
backing. The sort key array uses at most eight entries, checked against
the envelope at compile time. Intrinsic parameter IDs in
[Vec operations](../src/vec_ops.rs) use the fixed operation name. A SHA-256
fingerprint rendered elsewhere has 64 hexadecimal digits, independent of
the descriptor length. The forecast gives no new bound on a JSON export,
the entire cleanup plan or cumulative builder traffic.

The original buffer multiplicity covers separate owners, including old and
new backing during growth. The existing HIR copy allowance for retained
strings and indexes stays in force. This derivation changes only the
per-buffer ceiling. It does not release a live reservation. The
[previous ShiftSim experiment](evidence/opt903-loan-release-20261113/README.md#descriptor-construction-and-decode-at-the-original-limit)
moved a refusal to a later dependency. Passing an earlier step does not
establish complete application admission.

## Where the forecast changes

The mode-six identity walk uses the same authored expression roots as the
raw structural census. Only the local function occurrences in those roots
can reduce the HIR text term. The raw synthetic AST debit, carried imports,
generated defaults, generic instances, structural factor, identity slots and
live constructor charges keep their prior formulas. Both full and retained
forecasts use the same source declarations. Source lookup requires a single
matching module and a unique type binding in this invocation's declaration
index. Foreign indices, conflicting aliases and unverified layouts receive
the full text charge.

Each of the first eight attempts in each module and forecast arm reserves
8,192 bytes from the identity walk's scratch budget before lookup, including
unsuccessful lookups. A ninth site cancels the entire module's reduction.
The proof reads at most 128 local types and imports together and at most
128 provider types. The original tier removes 6,291,456 forecast bytes per covered site from
the HIR text term. This amount cannot be subtracted from the live ledger.

## Small flat records in the final uncached forecast

[Issue #3357](https://github.com/wavect/semaprax/issues/3357) adds a
1,024-byte tier after the unchanged 4,096-byte predicate. The original
16,384-byte fallback still applies whenever that predicate fails. An
authenticated record with at most five fields can use the smaller tier
when its record and field IDs each occupy at most 28 UTF-8 bytes, each
field name occupies at most 64 bytes and the actual selector occupies at
most 349 bytes. Every field is checked, including unselected fields. The
sort and single-field operations retain all earlier eligibility checks.

| Allocation or wire | Maximum bytes | Derivation |
| --- | ---: | --- |
| Zero-argument nominal | 42 | `8 + P(28) + 3` |
| Layout reservation | 276 | `P(12) + P(42) + 21 + 5 × (P(28) + P(6))` |
| Sort identity | 507 | `20 + P(42) + P(276) + 2 + 5 × (P(28) + 1)` |
| Unique or update identity | 381 | `25 + P(42) + P(276) + P(28)` |
| Single-field ascending selector | 68 | `64 + 4` |
| All-field replay selector | 349 | `5 × (64 + 6) − 1` |

The five-key bound covers the intermediate ascending sort for a single
field. The same growth argument as above gives at most 1,014 bytes for
a growing wire and 698 for a growing selector. Replay rejects repeated
IDs before rebuilding names and looks up each field before appending
its separator. Even a stale wire can therefore append at most five
distinct names before rejection. Incoming wire validation keeps its
own full bound. The shared-backing layout check uses 507 bytes and
the compile-time key check covers five entries.

Each of the first eight attempts in each arm prepays 2,048 additional
scratch bytes immediately after the original 8,192, even when lookup
or either predicate fails. These 256 eight-byte words cover the borrowed
arguments, results, length and layout checks and at most five iterator
steps plus termination. There is no new growing storage. The ninth site
still cancels the entire reduction. Nothing refunds a reservation.

The small tier keeps `8 × 1024 × 64 = 524,288` forecast bytes per site,
a further reduction of 1,572,864 from the original tier. The scratch
invoice is separate. The [paired controls](../src/workspace_graph/expected_projection/descriptor_discount/forecast_tests.rs)
recover the two earlier producer sources at `621f0419c` and select the
earlier price and payment in both arms. The [allocation controls](../src/workspace_graph/expected_projection/descriptor_bound/physical_tests.rs)
cover the ShiftSim layouts, maximum inputs, production source encoding,
stale replay and teardown. Application qualification still requires
the original 64 MiB image and the [whole-forecast comparison](evidence/opt-legacy-20261227/README.md#recheck-at-e41f56a87).
