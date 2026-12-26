# Wasm Text Toolkit v1

Audience: language users and compiler contributors.

Status: additive implementation authored; complete hosted verification pending.

This additive profile owns checked Text Toolkit v1 lowering, borrowed-to-owned
String conversion, numeric conversions, bytewise String comparison, and Copy
or owned String variant matching. Existing internal String v1 and Copy Variant
String Settlement v1 selectors, imports, descriptors, and host bytes remain
frozen. The additive Toolkit selector also admits the closed String Collections
profiles through checked collection imports and a bounded generated host arena.
It also lowers `str_as_bytes` over an authenticated, full, nonprojected owned
String view, in either the exact fused spelling
`str_as_bytes(string_as_str(owner))` or the named `str`-view chain. Independent
HIR validation must prove the `SliceView` loan reaches the live owned String;
borrowed external roots, projected roots and forged provenance remain outside
this profile. The existing private byte-slice carrier import is reused, with no
new capability or public String/Slice ABI. The frozen default Web profile and
the standalone internal String v1 selector continue to refuse this shape.

## Entry points and authority

`wasm::internal_strings::emit_text_toolkit_module` selects 1–32 explicitly
identified scalar exports. Public parameters/results remain `i64` or `bool`;
internal checked calls may transport the admitted Copy scalars, String, borrowed
`str`, Copy variants and records, classes whose every field is a Copy scalar with
their methods and upcasts, and independently admitted owned String
variants, typed Map/Set and legacy Map values, and bounded owned text records.
Own/Borrow parameters and aggregate result pointers use the
same validated internal ABI as aggregate Wasm. Source verification and independent
HIR/cleanup/layout replay precede admission and emission.

`build_toolkit_web_from_source` and single-source
`build --target web --profile text-toolkit-v1 --export <id>` publish the fixed
fresh-directory inventory after rechecking the bounded source snapshot. The
compiler descriptor is `semaprax.wasm-text-toolkit.v1`, the trusted runtime is
`semaprax.wasm-text-toolkit.runtime.v1`, and the package manifest is
`semaprax.web-text-toolkit.v1`. Generated TypeScript includes normalized Text,
conversion, collection, and filesystem outcomes. The browser UI authenticates the descriptor
before constructing controls, and the runtime authenticates the exact module
bytes and closed import/export inventory before instantiation.

The default Web package also takes the
[files themselves](TEXT-TOOLKIT-V1.md#input-files-and-environment-of-a-web-package).

`instantiate(bytes, {fileReadText: {read(pathBytes, maximum)}})` supplies optional
read-only authority. The callback receives a copied relative path and the
maximum of 1048576 bytes; it returns `{ok:true, bytes:Uint8Array}` or
`{ok:false, code:1..7}`. It must be synchronous. No ambient filesystem, browser
storage, working directory, process, or network operation supplies this authority.
An absent provider selects filesystem `AUTHORITY_DENIED` before validating the
path. Source `fs.read` effect/permit checks still apply. An invalid provider
shape/status poisons the instance rather than acquiring a semantic failure code.

## Checked transport

The standalone ten-import arena prefix is unchanged. The additive profile
appends numeric text constructors and a comparator, followed by only the text
operations selected by the exact checked function closure, in catalog order.
When that closure uses collections, two exact `env` imports follow the Toolkit
imports: `spx_collection_checked_v2` and `spx_collection_drop_v2`. If the
closure reads an authenticated owned-String byte view or uses `file_read_text`,
the final import is `env.spx_bytes_get`; it authenticates the existing String
token and returns the indexed byte or the established `-1` out-of-range
sentinel. A closure receives only the imports its selected operations need.
The runtime validates import count, order, module, name, and kind exactly. The
byte getter is private runtime transport and does not add a public String or
Slice ABI. A closure without collections gains neither collection import nor
a collection arena.
The aggregate profile appends its selected checked text imports after the
existing optional String group; later host groups use that dynamic count.

Each checked text import accepts its left-to-right evaluated operands and one
aligned, frame-bounded output pointer. It returns status zero or an operation's
closed failure set. The compiler authenticates that set, executes the exact
canonical operation-failure cleanup vector, and branches with the selected
status. Cleanup cannot replace it. A result is loaded only after status zero.
`string_to_i64` produces a zeroed 16-byte presence/i64 packet; emission validates
its exact compiler-owned `Option<i64>` layout and converts presence to the
actual declaration-order tag. It never assumes authored tag ordinals.

Wire statuses 21–22 normalize to `semaprax.convert.v1` codes 1–2, statuses 23–25
to `semaprax.text.v1` codes 1–3, and 65–71 to
`semaprax.filesystem.v1` codes 1–7. They are private adapter transport, not new
source failure domains. Unsupported or forged status values fail stop.
Collection statuses 26–29 retain `semaprax.map.v1` codes 1–4; statuses 30–33
retain `semaprax.map.v2` codes 1–4. Checked collection results publish only after
status zero, and use the same independently replayed operation-failure cleanup.
Collection arena capacity refusal uses the existing status 11 transport and
the causes `collection_owners`, `collection_bytes`, or `collection_tokens`.

Slice checks signed byte ranges before UTF-8 boundaries. Find permits byte
starts inside a code point and an empty needle matches exactly at `from`.
For `build --target web --profile text-toolkit-v1`, Find and Contains share
the ordinary Web two-way byte search. It returns the first matching offset
in linear worst-case time with constant auxiliary space. Both operations
borrow authenticated buffers. An invalid Find offset returns status 23 and
leaves the result slot untouched. The frozen internal String v1 and Copy
Variant hosts retain their previous Contains loop, which can rescan a long
matching prefix at every position. The separate literal-format-v1 host
also keeps its existing search code.

ByteAt returns the unsigned byte as `i64`. Trim removes only the six specified
ASCII whitespace bytes. Decimal parsing accepts an optional minus followed by
one or more ASCII digits, rejects overflow and all trailing text, and permits
`-9223372036854775808`. Comparison uses unsigned UTF-8 bytes, including NUL,
with prefix-before-extension ordering. Borrowed-to-owned conversion copies.
File reads preserve the existing path grammar and operation/reservation/file
bounds and validate the complete file as UTF-8 before publishing an owner.

## Generic functions

A selected function may call a generic function. Its checked instances, one for
each used list of type arguments, are lowered like authored functions: the same
type and expression rules apply to each, and the bounds on functions, nodes,
stack, owners and cleanup work count each. The other String selectors refuse
such a call with `SPX-W111`. Exports stay authored functions.

## Program output

A function may write with `stdout_write`, `stderr_write`, `stdout_append`,
`stderr_append` and [`println`](PRINTLN-V1.md). When a selected function
declares `process.stdout.write` or `process.stderr.write`, the module gets one
more import, `output_write(bytes: i64, flags: i32) -> i32`, after the selected
text operations. The descriptor and the manifest list the effects under
`capabilities`. The import is the only way out for these bytes; neither the
module nor the runtime touches a console. Other modules keep their exact bytes.

| Flag | Meaning |
| --- | --- |
| 1 | stderr instead of stdout |
| 2 | `bytes` is a fixed-array view in guest memory instead of a String token |

The runtime copies each write into a buffer of the running call. Both channels
share 65,536 bytes. A write over the budget gets wire status 72, which is
`semaprax.command-output.v1` code 1, and the call releases its owners. An append
takes its exit in the cleanup plan; a plain write has none and uses the exit of a
refused allocation.

### Limits

A text may hold a whole file, or be longer than the output budget so that the
write is what fails. The default limits of a module of this profile are
therefore larger than those of
[internal-strings-v1](WASM-INTERNAL-STRINGS-V1.md#runtime-bounds-and-publication):

| Option | Default | Outcome cause above it |
| --- | ---: | --- |
| `max_string_bytes` | the live limit, at least 65,536 | `value_bytes` |
| `max_live_bytes` | 16,777,216 (16 MiB) | `live_bytes` |
| `max_cumulative_bytes` | 67,108,864 (64 MiB) | `cumulative_bytes` |

An embedder lowers a limit when it generates the module. Every value it gives is
in force, also one that equals a default of another module; a limit it leaves
out keeps the default above:

```rust
let options = InternalStringOptions {
    max_live_bytes: Some(1_048_576),
    max_cumulative_bytes: Some(4_194_304),
    ..Default::default()
};
let module = emit_text_toolkit_module(&program, &export_ids, options)?;
```

The descriptor shows the limits in force. A text over one of them ends the call
with `kind` `capacity` and the cause of the table, before the write. The CLI web
builder uses the defaults.

A success outcome of such a module is `{kind, value, stdout, stderr}`, with two
fresh `Uint8Array` values. The runtime adds them after the exported function,
its contracts and its cleanup succeeded and the arena settled. Every other
outcome drops the bytes, and the next call starts empty. The host writes stderr
before stdout; the generated page shows both above the outcome.

`str_as_bytes(text)` written in place is admitted for a live owned String,
proved by its loan, and for a `str` parameter. The gate is
`tests/language/printing_web.rs`; its page test uses a stub of the browser
objects, not a browser.

## Ownership, budgets, and gates

The standalone arena authenticates positive opaque tokens and exact extents;
String views retain the compiler-proved owner's token. Aggregate carriers use
the separate tagged owned byte arena. The representations are never exchanged.
For the toolkit's owned-String byte view, the existing String carrier is
borrowed through the compiler-authenticated full-root `SliceView` loan and
passed to the authenticated byte-read operation used by other admitted views.
The slice remains non-owning and the String finalizer remains governed by the
canonical cleanup plan.
The existing derived owner/stack limits, expression/function/literal/module
work bounds, allocation refusal cause, and explicit per-owner finalizers apply.
The host never bulk-clears an arena to hide a missing finalizer. Failed entries
must settle every live owner before returning their normalized outcome.
Optional `maxOwnedCollections` is 1 through the descriptor's derived owner
capacity (default: its minimum with 16); `maxOwnedCollectionBytes` is 1 through
8388608 (default: 8388608). Smaller valid quotas select capacity outcomes and
canonical cleanup; malformed configuration fails before ordinary execution.

Condition and match child scopes compose the independently replayed canonical
cleanup plan. Condition temporaries settle before either Bool outcome; lazy
operands remain lazy. Existing String selectors refuse condition allocations
that require this additive profile. Allocation refusal retains the arena's
existing capacity outcome and generated cleanup sweep.

Executable gates are `tests/language/wasm_text_toolkit_v1.rs` and
`wasm::internal_strings::tests::toolkit`. They cover canonical source/graph and
artifact round trips, byte/NUL/Unicode and strict parse behavior, owned variant
calls/matches, String relational operators, repeated success/failure entries,
condition failures and lazy false-first behavior, fresh Web publication,
missing/invalid file authority, invalid UTF-8, over-bound output, forged provider
status, forged module bytes, and malformed ownership/cleanup proof controls.
Generated-package Node execution additionally exercises legacy and typed maps,
sets, record transport, removal, deterministic iteration, and repeated owner
settlement. This gate does not claim browser execution.
These gates were authored before combined-batch verification; no passing run is
claimed by this implementation record.
