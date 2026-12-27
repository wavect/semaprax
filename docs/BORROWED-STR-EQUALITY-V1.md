# Borrowed Str Equality v1

Audience: compiler contributors and reviewers.

Status: source implementation checkpoint for OPT #767; current-head executable
qualification is pending. This is an exact-byte comparison of two already
admitted `borrow str` operands. `==` returns true precisely when their byte
lengths and every UTF-8 byte agree; `!=` is its Boolean complement. Empty
views, embedded NUL and Unicode retain their bytes. Unicode normalization
and character folding are not added. A mixed Str/String pair whose String nothing
lends (see [String Plus v1](STRING-PLUS-V1.md#views-in-the-text-functions)) retains
SPX-T207, or SPX-T208 for an ordering.

`<`, `<=`, `>` and `>=` order two views by unsigned bytes, a proper prefix first, as
for two `string` values (#3053). The interpreter and native code compare the two
backings in place. A Wasm module uses the comparison of owned texts, which reads the
carrier of a view as well, so it has the String imports of `string_compare`. An export
that takes borrowed text has no such import: a module with one refuses the ordering
with `SPX-W119`, and one of scalar exports without a record or variant with `SPX-W115`.

Operands execute once, left to right. Existing lazy Boolean evaluation,
owner-root/projection/generation validation and last-use loans remain required.
Comparison creates no owner, String clone, byte copy or runtime allocation.
Existing source/HIR validation precedes all receiving backend paths.

The interpreter compares the actual borrowed backing. Native validates both
length-delimited views before a length check and bounded memcmp (no empty
pointer dereference). For each operand of equality and ordering, native code may
reuse an earlier complete check under the same immutable direct-binding
rule as `str_byte_at`. Foreign parameters still undergo validation at entry,
even when the comparison will fail on length. Literals, aliases, projections
and values without that proof retain the check at the comparison site.
In a keyword match each attempted literal still incurs validation. The
`borrowed_text_byte_at::native_keyword_comparisons_reuse_checked_operands_but_validate_foreign_views`
probe counts these calls separately from checks of the input at O0 and O2.

Aggregate Wasm reuses its authenticated StartsWith
receiver and exact length equality: tagged owned/provider handles stay tagged,
while ordinary guest views use the existing range helper. Neither route uses
packed pointer identity as equality.

Public borrowed-text Wasm retains its existing raw wrapper ABI and validates
both parameters in authored order before target entry. Its cumulative 65536
root-byte bound and UTF-8/range status 2/1 are unchanged. An additive module
helper is emitted only when Str Eq/Ne occurs; modules without these operations
keep their existing helper and wrapper indices and bytes. Public signatures
and borrowed-return/root admission are unchanged.

Owning gates are `--test language borrowed_str_equality::` (four bodies): canonical
round-trip/graph and hostile type/mode/root/ordering/loan controls; exact-byte
interpreter/native O0/O2 with allocation counts and late postcondition failure;
aggregate Wasm tagged owners, lazy skip, exact failure and same-instance
settlement; the existing `--test owned_data owned_leaf_vec::string_slots::borrowed_and_owned_slot_views_share_nul_utf8_storage_and_expire_before_owned_calls` adds actual Vec-slot Eq/Ne and alias reads with its unchanged no-copy allocator oracle; public text distinct addresses, differing lengths, NUL, invalid
second root, cumulative exact/one-over limit and failure/reentry. The existing
ShiftSim 15-case original-source oracle remains independent of its live
`a != b` adoption; no corpus or resource ceiling is changed.
