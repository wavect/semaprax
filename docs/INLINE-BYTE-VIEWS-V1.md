# Inline byte views

A standalone SEMAPRAX program or a [joined Project](#import-a-helper)
can return a read-only byte view from a `view_` helper. The compiler infers which input supplies the result. The view and its range descriptor stay in the caller.
This matters on WebAssembly, where the next call can reuse the previous
callee's frame. Two live results of equal length must keep their own roots.

## Use a helper

```text
@id("headers.view_prefix")
fn view_prefix(input: borrow Slice<u8>) -> Slice<u8>
{
    byte_range(input, 0usize, 2usize)
}
```

In the caller, write `let first_prefix = view_prefix(first_bytes);`.
Pass the helper a named slice such as `let first_bytes = array_as_slice(first);`.
A later helper can take the previous result. To use the
[complete example](../tests/fixtures/inline-views/headers.spx), pass the
authored file directly to the compiler.

```sh
file=tests/fixtures/inline-views/headers.spx
semaprax check "$file"
semaprax run "$file"
semaprax run "$file" --native
semaprax graph "$file"
```

The example reads two prefixes and returns 42. The compiler replaces each
initializer with an alias or `byte_range` in a private copy and checks that
copy before execution. Both operations reuse the caller's storage.
`fmt` retains helper declarations, calls and comments. Keep editing the
authored source.

## Return a window at caller-provided offsets

A packet parser can first check a header and then extract a payload whose
position varies between records. Name both offsets in the caller.

```text
@id("headers.window")
fn view_window(input: borrow Slice<u8>, start: usize, end: usize) -> Slice<u8>
{
    byte_range(input, start, end)
}
```

With a live named slice `packet` and two named `usize` values, write
`let payload = view_window(packet, start, end);`. The caller takes three
immutable snapshots from left to right. The range is relative to the
supplied slice, even if it is itself a subrange. Equal endpoints give
an empty view. Reversed or out-of-bounds endpoints fail the ordinary
range check. No byte payload is copied. The selected owner must remain
live until the last read of the result.

The helper must take the slice first and both scalar parameters by value.
Pass all three parameters directly to `byte_range` or to another window
helper in the same order. For example, a packet library can expose the
following helper over a local or imported `view_window`.

```spx
@id("packet.payload")
fn view_payload(packet: borrow Slice<u8>, low: usize, high: usize) -> Slice<u8>
{
    view_window(packet, low, high)
}
```

Every wrapper must supply its own three named parameters unchanged.
Reordering or repeating parameters inside the wrapper, using computed
bounds or forwarding to a different signature fails with `SPX-Y107`.
A caller can still supply the same value for both offsets. The source
verifier checks the snapshot types and binds each endpoint to its own
local ID. A chain of wrappers contributes one terminal range check,
relative to the immediate input slice.
[Examples and checks](../tests/language/printing_web/inline_views/windows.rs)
also cover repeated actuals and a move before the last read.

## Strip a fixed header

Use the length of the same parameter to return the rest of a packet.

```text
@id("headers.view_body")
fn view_body(packet: borrow Slice<u8>) -> Slice<u8>
{
    byte_range(packet, 2usize, byte_len(packet))
}
```

With `let body = view_body(frame);`, a two-byte frame yields an empty
view. A shorter frame fails the ordinary bounds check. If `frame` is a
window into a larger buffer, the end is the end of that window. The
result keeps the original buffer borrowed through the last read.

The start must be a literal. The argument of `byte_len` must be the same
parameter as the source of `byte_range`. A wrapper can forward this
suffix and take a literal range of it. Each step checks its own bounds.

## Select one of two inputs

```text
@id("headers.view_payload")
fn view_payload(header: borrow Slice<u8>, payload: borrow Slice<u8>) -> Slice<u8>
{
    byte_range(payload, 0usize, 2usize)
}
```

With `let part = view_payload(first_bytes, second_bytes);`, both slices
must be valid at the call. The result borrows only `second_bytes`.
If the buffers are independent and there are no other live loans, the
caller may move the first buffer immediately. Moving the second before the
last read of `part` is an error. Repeating one input is valid and keeps
that root borrowed. A range of an earlier result retains its original root.

The compiler infers the input from the parameter used by the helper body.
For two inputs it emits two fresh immutable aliases in argument order,
checks their slice types and provenance, and forms the result from the
selected alias. An unknown or expired argument is an error even if the
helper returns the other one. No runtime selector or conditional lifetime
is inferred.

Every argument receives a fresh, typed alias, including the sole input of
a one-argument helper. An owner passed in place of a slice is a type
error. Other signatures still follow the
[returned-view diagnostics](RETURNED-VIEW-DIAGNOSTICS-V1.md).

## Forward another helper's result

A helper can delegate to another checked helper. For example, a packet
library can expose a two-input function while keeping its bounds in a
single-input helper declared later.

```text
@id("acme.bytes.pick")
fn view_pick(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {
    view_swap(b, a)
}

@id("acme.bytes.swap")
fn view_swap(x: borrow Slice<u8>, y: borrow Slice<u8>) -> Slice<u8> {
    view_tail(x)
}

@id("acme.bytes.tail")
fn view_tail(bytes: borrow Slice<u8>) -> Slice<u8> {
    byte_range(bytes, 1usize, 2usize)
}
```

With `let part = view_pick(header, payload);`, the result borrows byte
index 1 of `payload`. The caller must supply two live slices. After the call,
only the selected input needs to stay live for `part`. A slice-only wrapper may
reorder or repeat its parameters. Each argument must be a named slice
parameter of that wrapper, including arguments the callee discards.

The compiler follows each helper's single outgoing call to its terminal
parameter or range. It resolves every declaration once and maps the
selected input back through each call. There is one runtime bounds check
for each range step. The graph and [package
report](../tests/project/view_report.rs) show the resulting input and
range on each helper. The [locked import](../tests/project/returned_views.rs)
uses the same rules. Helpers remain source-only.

Cycles, missing helpers, shadowed names, wrong arity, computed arguments
and generic forwarding fail with `SPX-Y107` even in unused helpers. See
the [standalone examples](../tests/language/printing_web/inline_views/forwarding.rs).

## Take a range of a forwarded result

A wrapper can apply one literal range to the result of its forwarding
call. For example, a packet decoder can trim a header in one helper and
extract a bounded field in another. The caller sees only the final view.

```text
@id("acme.packet.field")
fn view_field(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {
    byte_range(view_inner(b, a), 1usize, 3usize)
}

@id("acme.packet.inner")
fn view_inner(x: borrow Slice<u8>, y: borrow Slice<u8>) -> Slice<u8> {
    byte_range(x, 2usize, 8usize)
}
```

With `let field = view_field(header, payload);`, the result borrows bytes
3 and 4 of `payload`. The compiler resolves the ultimate input and keeps
the ranges as an ordered chain. Execution checks the inner bounds 2 to 8
against `payload` first, then checks 1 to 3 against that six-byte view.
A five-byte `payload` fails at the inner step even though a
flattened range of 3 to 5 would fit. A later range that widens past the
preceding view fails its own check. Empty and reversed literal ranges
follow the ordinary `byte_range` behavior at execution.

Each wrapper adds at most one step. The callee may be a ranged helper,
another ranged wrapper or a helper that returns a parameter unchanged.
A declaration may accumulate up to 16 steps including those of the
helpers it forwards to. The first declaration that exceeds this total
gets `SPX-Y107`, even when it is unused. The forwarding rules above
apply unchanged, including named arguments, expired inputs and cycles.
Writing `byte_range(byte_range(...), ...)` directly in a helper,
arithmetic on bounds and a range expression in a helper argument remain
outside this profile.

Across successive calls the ordinary limit of 64 range steps from a
single root still applies. An alias keeps the existing count. A plain
`byte_range` adds one, and a projected call adds the number of ranges
selected from its declaration. At HIR resolution, `SPX-H006` points at the
first range or helper call that would exceed 64. Checking projected
helpers resolves their core immediately. For ordinary named ranges,
the source-only check precedes this limit.

For a straight chain of 16 through 64 literal ranges from one borrowed
slice parameter to a final `byte_len`, cleanup replay checks the ordered
calls, each success edge and each immediate failure exit directly against
the resolved body. The compiler still checks the structural work budget.
Bodies with owners, branches or contracts use the general replay rules
and can reach their own work limit before the view reaches 64 steps.

In the private copy, each step before the last binds a fresh immutable
alias in execution order. The compiler authenticates every intermediate
alias against the checked slice provenance and the ultimate root. The
chain uses the existing `byte_range` operation, so there is no new
runtime ABI and no ownership transfer. Moving the owner before the last
read of the final view is still `SPX-T265`.

[Range tests](../tests/language/printing_web/inline_views/ranges.rs) cover
relative bounds, failure order, the depth limit and lifetimes.

## Select a field of an owned record

Two views can refer to different buffers in one record. Bind each field as
a named slice before the call. For example, with the two-input helper below,
the left buffer can move after the call while the right buffer stays borrowed.

```text
@id("audit.second")
fn view_second(first: borrow Slice<u8>, second: borrow Slice<u8>) -> Slice<u8>
{
    second
}
```

```text
let left = bytes_as_slice(packet.left.payload);
let right = bytes_as_slice(packet.right.payload);
let chosen = view_second(left, right);
let alias = chosen;
let view = byte_range(alias, 1usize, 2usize);
```

In the [executable example](../tests/language/printing_web/inline_views/records.rs),
a second helper takes the range. One task reads it while a sibling task
consumes the other buffer. The mixed scope executes serially. Moving
the selected field before its last read is a
[compile-time error](../tests/language/printing_web/inline_views/record_errors.rs).

## Choose a packet layout before taking a view

A conditional can defer a range check until it knows the packet layout.
The branches below can have different owners, lengths and offsets.

```spx
let count = if short {
    let part = view_window(header, zero, header_end);
    byte_len(part)
} else {
    let part = view_window(payload, skip, payload_end);
    byte_len(part)
};
```

The compiler checks both branches and keeps every snapshot and range
inside the selected arm. A bad range in an unselected arm does not run.
The two `part` bindings have different result identities. Each is tied
to the argument aliases in its own lexical block, even when both branches
give their inputs and offsets the same names. A view cannot escape its
block. The owner must remain available until the last read on that path.

Use an `if` as the tail of the function or the complete initializer of an
ordinary immutable `let`. The same forms can nest in its arms. Applications
in both arms count towards the module limit. The condition, loops, plain
nested blocks and arguments to other calls do not gain helper applications.

## Import a helper

An ordinary Project without a `profile` can import a helper from a locked
source dependency. Give the provider function an explicit identity. Its
authored name must start with `view_` and have a nonempty suffix. For
example, the provider can select the second of two inputs.

```text
@id("acme.bytes.pick")
fn view_pick(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8>
{
    b
}
```

The consumer can use an alias even when it defines its own `view_pick`.

```text
use function @id("acme.bytes.pick") from acme.bytes as select_remote;
```

With `let remote = select_remote(left, right);`, the result borrows
`right`. Use `semaprax lock . --verify` to check the pinned inputs, then
`semaprax graph --joined .` to inspect `graph.inline_views`. Follow the
helper ID and input index to the caller's root. The linker resolves the
import by ID before checking any call. It may rename colliding declarations
internally. The provider's spelling determines helper eligibility.

The [locked consumer](../tests/project/returned_views.rs) reads the local
result, transfers its owner and then reads the imported result. Moving the
second owner too soon points to the transfer and live view in the consumer.
The [name collision test](../tests/project/returned_view_names.rs) also checks
that a module named `view.payload` cannot turn an ordinary function into a
view helper.

A module in the Project can declare a helper used only by the Project's
tests. The linker first verifies the entire Project, including the test
application. If the smaller entry join retains helpers and has no calls,
the linker checks those declarations, removes the unused helpers from that
join and checks the resulting entry. The authored revision and whole
program retain the declarations. The [entry selection tests](../tests/project/returned_view_names.rs)
cover malformed templates and a missing application in both modules.

The [package report](PACKAGE-REPORT-V2.md#source-only-byte-views) describes
the provider relationship. The provider must itself pass standalone checking,
including at least one application. The same core checks below apply after
the [Project linker](PROJECT-PROGRAM-V1.md#dependencies) joins the sources.

## What the compiler checks

- Use a self-contained module with at most 1 MiB of canonical source and
  256 functions. The standalone or joined module must have no remaining
  imports, exports, interfaces,
  protocols, agents or permits. Up to 256 plain local records may contain
  scalar, `Bytes` and other local record fields. Generics, invariants,
  extensions and other type declarations are outside this profile.
  Ordinary [layout and ownership checks](NESTED-OWNED-BYTE-RECORDS-V1.md)
  still apply. Function and record names must be distinct. Record, field
  and function identities must be unique before helpers are removed. The compiler reserves
  the `core.` prefix for its own operations on this helper path. Bodies and
  contracts may contain up to 64 expression levels including their root.
- A template has an explicit `@id`, a name beginning with `view_` and a
  nonempty suffix and a byte slice result. The [window form](#return-a-window-at-caller-provided-offsets)
  takes one slice and two offsets and may forward them unchanged. Other forms take one or two distinctly
  named borrowed byte slices. The expression is a parameter, its range with two
  literal `usize` bounds, a [suffix](#strip-a-fixed-header), a forwarding
  call or a literal range of a forwarding call. A declaration resolves to at most
  16 range steps. The ordinary range operation checks each step's bounds
  at execution.
  Contracts, effects, generics, local owners and other computed bounds on a
  template are outside this profile. Invalid declarations use `SPX-Y107`.
- Supply 1 to 256 applications. Each initializes one immutable `let` in
  the outer function body or a [conditional arm](#choose-a-packet-layout-before-taking-a-view).
  Outside helper declarations, other nested uses,
  shadowing a helper, mutable bindings
  and inline argument expressions get `SPX-Y108`. Ordinary diagnostics
  apply to the lowered code. In particular moving the owner before the last
  read of its view is `SPX-T265`. For a live result on an earlier line,
  the related location points into the original input. The diagnostic
  omits generated alias names.
- The compiler resolves and checks the transformed tree. It verifies
  the selected argument and the ultimate root using checked slice
  provenance. A second argument may describe a different range of the
  same owner, so root equality alone cannot identify the selected range.
  No caller supplies a graph, proof or source mapping.

## Inspect the result

For a module using these helpers, `graph` adds an `inline_views` object.
Its `views` array identifies the authored declarations. A view with no
range step has `"range":null` and a view with one step has
`"range":[lo,hi]`. A view with several steps replaces that property with
`"ranges":[[lo,hi],[lo,hi]]`, listing each step in evaluation order
relative to the preceding view. A suffix records the symbolic end as
`"byte_len"`. A dynamic window records
`"range":[{"parameter":1},{"parameter":2}]` with zero-based positions in
the helper signature. This describes the two checked arguments and
carries no runtime byte offsets. For example, `"ranges":[[2,"byte_len"],[0,1]]` first
skips two bytes and then selects the next byte. The `calls` array
links each helper to the checked caller, result and owner. For a field,
`projections` lists the stable field IDs from that owner to its borrowed
leaf, in order. A whole buffer omits this key. The explicit report below
uses the same path. The graph
revision covers the authored program. The executable nodes represent
the lowered core. Generated names use the canonical source, so changing
whitespace or comments preserves these links.

For a separate copy of the executable core, use
`semaprax hygienic-gen "$file" --inline-views`. This inspection command
also caps input bytes at 1 MiB. It prints and checks the canonical core
again. Adding `--json` emits `semaprax.inline-views.v1`, including the
original byte spans that the ordinary graph omits.
The two SHA-256 digests identify
the exact input and output bytes. `views` lists the helper identities and
their arity, zero-based result input and the same `range` or `ranges` facts
as the authored graph. In source order,
`calls` records each caller, helper, argument list in source order, selected
input index and argument name, binding, original call byte
span, result ID, root ID and number of range steps. `graph` describes the
canonical core. Regenerate after edits. The report grants no authority.

[Ordinary execution](../tests/language/printing_web/inline_views/ordinary.rs)
and [refusal cases](../tests/language/printing_web/inline_views/ordinary_errors.rs)
check the authored program directly.
[Projection checks](../tests/language/printing_web/inline_views.rs) cover
distinct owners, reborrowing, last use, diagnostics and the core graph.
[Two-input cases](../tests/language/printing_web/inline_views/two_inputs.rs)
check the inferred input across engines. [Refusals](../tests/language/printing_web/inline_views/two_input_errors.rs)
cover conflicts on either input. This projection has no borrowed-result ABI,
exclusive loan or independently compiled lifetime contract. The joined
route requires the checked helper body and the consumer source.
