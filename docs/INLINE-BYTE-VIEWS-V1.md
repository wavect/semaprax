# Inline byte views

A checked source projection for #3987 lets a helper select a read-only view
of its caller's bytes. The view and its range descriptor stay in the caller.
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
[complete example](../tests/fixtures/inline-views/headers.spx), choose a fresh
output path and keep the original file.

```sh
file=tests/fixtures/inline-views/headers.spx
semaprax hygienic-gen "$file" --inline-views --json
semaprax hygienic-gen "$file" --inline-views > headers-core.spx
semaprax run headers-core.spx
```

The example reads two prefixes and returns 42. The compiler replaces the
initializer with a local alias or `byte_range` and removes the templates.
Neither operation copies the payload.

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

Ordinary `check`, `run` and `build`
still [refuse borrowed results](RETURNED-VIEW-DIAGNOSTICS-V1.md) on the input
file. Use the generated core for execution, formatting and semantic edits.

## What the compiler checks

- Use a self-contained module of at most 1 MiB and 256 functions with no
  imports, exports, type declarations, protocols, agents or permits.
  Give each function a distinct name and identity.
- A template has an explicit `@id`, a name beginning with `view_` and a
  nonempty suffix, one or two distinctly named borrowed byte slices and
  a byte slice result. The expression is exactly one parameter or its range
  with two literal `usize` bounds. The ordinary range operation checks bounds at execution.
  Contracts, effects, generics, local owners and computed bounds on a
  template are outside this profile. Invalid declarations use `SPX-Y107`.
- Supply 1 to 256 applications. Each initializes one immutable `let` in
  the outer function body. Nested uses, shadowing a helper, mutable bindings
  and inline argument expressions get `SPX-Y108`. Ordinary diagnostics
  apply to the lowered code. In particular moving the owner before the last
  read of its view is `SPX-T265`. For a live result on an earlier line,
  the related location points into the original input. The diagnostic
  omits generated alias names.
- The compiler resolves and checks the transformed tree, obtains the root
  of every result from checked slice provenance, prints the canonical core,
  then parses and checks that core to produce its graph. It accepts no
  graph, proof or source mapping as an input to expansion.

## Inspect the result

`--json` emits `semaprax.inline-views.v1`. The two SHA-256 digests identify
the exact input and output bytes. `views` lists the helper identities and
their arity and zero-based result input, with a null range for an alias. In source order,
`calls` records each caller, helper, argument list in source order, selected
input index and argument name, binding, original call byte
span, result ID, root ID and number of range steps. `graph` describes the
canonical core. Regenerate after edits. The report grants no authority.

[Focused checks](../tests/language/printing_web/inline_views.rs) cover
distinct owners, reborrowing, last use, diagnostics and the core graph.
[Two-input cases](../tests/language/printing_web/inline_views/two_inputs.rs)
check the inferred input across engines. [Refusals](../tests/language/printing_web/inline_views/two_input_errors.rs)
cover conflicts on either input. There is no borrowed-result ABI, exported lifetime inference, exclusive
borrow or cross-package transfer in this projection.
