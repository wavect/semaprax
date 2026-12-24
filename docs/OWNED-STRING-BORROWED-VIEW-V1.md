# Owned String Borrowed View v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, or separately provisioned observations below retain
their narrower scope; public promotion and broader product completion remain
separately gated.

Audience: language users, compiler contributors, and ownership reviewers.

The separate [Rooted String Views v1](PROJECTED-STRING-VIEWS-V1.md) successor
authors authenticated record-field operands and Graph v73. Its source-only
status does not inherit this older profile's hosted evidence.

`string_as_str(value)` is compiler-owned `core.string.as-str`. It takes one
unprojected named owning `string` place and returns a non-escaping `borrow str`
view. It does not transfer, clone, drop, or settle the owner, which remains the
sole cleanup root.

Resolution emits `BorrowPlace` with the exact operation identity and owner
`ValueId`. Source verification and checked-HIR validation reject literals,
ordinary call results, projections, moved roots, wrong storage types, and forged
non-view operation identities. Ordinary loan tracking binds a local view to the
same owner root and prevents overlapping moves for its lifetime. Canonical
source uses the reserved spelling `string_as_str`; the semantic graph exposes
`core.string.as-str` and the rooted borrow relationship.

For a byte-only consumer, the exact source composition
`str_as_bytes(string_as_str(owner))` may be fused to a `Slice<u8>` view when
`owner` is one available, unprojected named owning String. Its HIR operation
remains `core.str.as-bytes`, with an `owned_string` provenance root and the
owner's `ValueId`; the SliceView loan protects that owner through the slice's
last use. This does not admit direct `str_as_bytes(owner)`, temporary or
projected owners, a borrowed view returned from a function, or mutable access.
The underlying String remains the only cleanup root.
Programs using this fused form select Graph v71, which versions its new
closed `owned_string` provenance root kind while retaining prior graph facts.
Programs without the exact composition keep their existing graph schema and
bytes.

This view is not the only authenticated root of an immutable borrowed-`str`
local. `arg_utf8(index)`, owned by [Bounded Language Command
I/O v1](BOUNDED-LANGUAGE-COMMAND-IO-V1.md), roots such a local on the single
invocation-owned argument arena, which is not a named in-scope owner and
therefore mints no loan: repeated or dynamic argument reads neither mint nor
recharge roots. Checked-HIR validation authenticates exactly the three
`borrow str` producers the resolver admits — a `borrow str` parameter, this
owning-String view, and the command-argument view — and rejects every other
value shape.

[Owned String Loops v2](OWNED-STRING-LOOPS-V2.md#immutable-input-and-borrowed-views-590)
additively admits these exact named views in loop bodies. Each iteration
retains ordinary root provenance, shared loans, and owner cleanup; constructing
a view does not release or transfer the owner.

`str_len_bytes` reads the authenticated view extent and selects no recoverable
operation failure. Its cleanup plan retains the ordinary call commit and all
owner/loan checks, without an impossible operation-failure source or exit.
Invariant failures for forged roots or UTF-8 stay invariant failures. Other
String/Str operation producer facts remain unchanged by this correction.
Authored `cleanup_plan::deferred_commit::total_len_tests::` controls cover a
real String cleanup root, preserved arithmetic failure, forged status rejection,
and the unchanged selected 33/4,096-row source plans; execution is pending.

Native lowering forms the existing length-aware `spx_str_v1` carrier over the
owner allocation. Frozen terminated-string profiles use their existing
terminated representation; length-delimited profiles use the authenticated
stored length. Wasm lowering retains the existing scalar carrier and validates
it through the admitted arena boundary where that boundary exists. The opaque
standalone internal-String profile does not yet admit this view because it has
no authenticated handle-to-borrowed-carrier conversion import. Neither backend
transfers or clears the owning carrier while forming the view.

The reference interpreter stores the exact logical owner identity and immutable
UTF-8 contents in its borrowed value. Its internal `Arc` materialization is an
abstract evaluator representation. It is not evidence of physical borrowing,
allocation equivalence, cost, performance, or runtime memory layout.

`change_function_signature` may use `borrow_str_from_owner` together with the
existing Bytes mapping for a bounded total of one through eight distinct owners.
Each String owner must have exactly one authenticated, unprojected, body-local
`string_as_str(owner)` use and no contract or other owner use. Every caller
stages original arguments once from left to right, derives views afterward in
mapping order, and retains ordinary caller cleanup. Full Project replay remains
the authority for loan lifetime, cleanup, profile, package-conflict, and target
admission.

This stage grants no escaping view, mutable view, projected String view, borrow
of a temporary, borrow `Bytes`, external ABI compatibility, automatic package
or consumer migration, network/filesystem/process authority, runtime execution,
physical allocation claim, or hosted evidence.

## Native owned extent and foreign ingress repair

An authenticated owned String view retains the allocation's exact UTF-8 byte
length. The ordinary String allocator and checked concatenation do not grant a
fixed 128-KiB String limit. Native programs whose checked expressions reach
`string_as_str` use an internal Str validator that checks non-null storage for
nonempty views, `SIZE_MAX`, `INT64_MAX`, and canonical UTF-8. The distinct
call-depth-zero entry validator rejects each foreign Str over 65,536 bytes
before reading its payload and retains the existing cumulative invocation
budget. Internal forwarding does not mint a new root or extend its lifetime.
Pure foreign-Str programs retain their existing emitted runtime bytes.

Generated C checks the UTF-8 of a view where it enters or is produced. Reads of
a `borrow str` parameter through `str_as_bytes`, `str_byte_at`, `str_len_bytes`
and `str_is_empty` rely on that check and do not walk the text again, so an
indexed loop takes linear time. Aliases, closure captures and the comparison
and search operations still check each operand.

The reference interpreter also searches the exact authenticated view extent.
It uses the standard byte-preserving String search without constructing a
length-sized prefix table; foreign-root and cumulative invocation admission
keep their existing limits. Forwarded owned views incur no new root charge.

All internal Str consumers use the same exact extent. The selected ordinary
native `str_contains` implementation uses critical factorization and constant
scratch space with linear search work, including needles above 65,536 bytes;
it allocates no prefix table or heap payload. The separate resource-output
String runtime remains governed by its own profile. `str_as_bytes` still obeys
the independently owned Slice envelope of 131,072 bytes: a larger String can
be consumed through Str operations but gains no larger Slice authority.

Owning executable qualification of this repair is pending. The authored
`owned_data::borrowed_str_native::owned_views` gates retain the original bulk
UTF-8 interpreter/native/Wasm settlement controls, add 131,072-byte byte views
and 262,144-byte Str forwarding, and check foreign extent refusal before
payload access. The 262,144-byte concatenation succeeds only on the reference
interpreter, native backend, and strict private Core-Wasm host; its browser
adapter gate requires the existing String-capacity refusal. The browser
allocation and concatenation ceilings are unchanged. A separate native matcher oracle covers periodic near-matches,
long needles, NUL and Unicode at O0/O2. These definitions are not execution
receipts or a broader public ABI grant.
