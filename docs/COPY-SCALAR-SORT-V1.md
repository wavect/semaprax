# Copy Scalar Sort v1

Audience: language users and compiler contributors.

Status: authored; focused verification is pending the complete OPT implementation batch.

`vec_sort<T>(values: own Vec<T>) -> Vec<T>` sorts the eight admitted Copy
scalar element types in ascending order. It consumes the input authority and
returns the same backing allocation with its next authenticated generation.
Length and capacity are unchanged; sorting allocates no payloads. Mutable
bindings admit `values = vec_sort<T>(values)` in ordinary bodies and admitted
loops, using the existing same-owner cleanup reservation. Values are staged
left to right; commit and cleanup follow the authenticated plan. Borrowed,
aliased or already moved inputs are rejected by their existing ownership rules.

Integers compare numerically, characters by Unicode scalar value, and booleans
with false before true. Floats use IEEE total ordering (Rust `total_cmp`):
negative NaNs, negative infinity, negative finite values, negative zero,
positive zero, positive finite values, positive infinity, positive NaNs.
Equal elements have no stability guarantee. Bytes, String and authored owned
payload elements remain outside this sorting operation; source admission and
independent HIR validation reject them.

The operation identity is `core.vec.sort`. Programs reaching the operation
select `semaprax.prelude.v12`; contracts v1–v10 remain byte-for-byte frozen.
Interpreter sorting and native in-place heapsort use the same ordering. The
aggregate Wasm lane appends an optional `env.spx_vec_sort_v3` import after the
existing Vec imports, before iterator, Box and String imports. Its signature
is `(i64 owner, i32 element_tag) -> i64 owner`; the provider validates the
carrier and tag, sorts its Copy scalar storage, invalidates the input token
and returns a distinct token for the next generation. Zero is an invalid
result. The import grants no filesystem, network or process authority.

Sorting has no language status. Every cleanup-plan constructor declares no
status source for `core.vec.sort` (or scalar `vec_clear`), so no
`ReturnFailure` exit exists for the occurrence in any lexical context. Native
lowering therefore never requests a context-selected failure route for it: a
non-success runtime token is a fail-stop invariant, matching the Wasm trap on a
zero token. If a plan declares a status for the occurrence, native emission
refuses instead of routing it.

String `<`, `<=`, `>`, and `>=` compare unsigned UTF-8 bytes lexicographically.
They borrow both operands, evaluate them left to right, and return bool.
Prefixes sort before longer strings, NUL is an ordinary byte, and supplementary
Unicode scalars follow their UTF-8 encoding rather than JavaScript UTF-16
order. Two `str` views compare the same way, and a `string` beside a `str` is lent
([Borrowed Str Equality v1](BORROWED-STR-EQUALITY-V1.md)). Other operand types must
match (`SPX-T208`). Other string arithmetic stays closed
with `SPX-T250`; [String Plus v1](STRING-PLUS-V1.md) owns `+`. `string_compare` retains its
existing -1/0/1 result. The native comparator is reachability-gated so older
programs retain their generated runtime text; the web projection uses the
same unsigned-byte rule. Wasm adds a selected String comparison import.

Authored regressions live in the existing `owned_data::vec_sort` and
`language::string_ordering` harness modules. They cover all Copy types, duplicate
values, empty vectors, loop renewal, capacity preservation, UTF-8 prefixes,
NUL and supplementary scalars, ownership refusal and independent HIR rejection.
The child `owned_data::vec_sort::lexical_context` covers a sort inside a
function with lexical `return` on every engine, plus refusal of a forged sort
status and of missing, wrong-context and foreign failure exits.
These are authored cases, not a claim of current-head successful execution.

The same native lane distinction applies to the existing admitted Copy-record,
String, Bytes and owned-record Vec carriers: Clear, Sort, SortOwned and SortBy
status-returning helpers must succeed or fail-stop, and Len/Capacity return a
value without inspecting a previous status token. Each receiver refuses a
declared status for its exact total occurrence. Fallible construction, push,
get, set, clone and reserve retain their exact canonical failure routes.
The two authored `owned_data::copy_record_vec::infallible_context` owners cover
these carrier families in a genuine lexical-loop return, cross-engine settlement
and forged status/missing/wrong-context/foreign failure exits; execution remains
pending.
