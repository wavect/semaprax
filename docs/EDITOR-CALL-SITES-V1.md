# Checked standalone call sites

The [standalone language server](../scripts/editor_lsp/README.md) adapts this
profile to navigation and versioned rename requests on unsaved buffers.

These one-shot `semaprax editor-buffer` operations read the exact UTF-8 bytes
from stdin. Each successful line of JSON has `schema` equal to
`semaprax.editor-buffer.v1`, `operation`, `source_sha256` (the `sha256:`
prefix followed by lowercase hex) and `projection`. All positions are zero-based,
half-open UTF-8 byte ranges over the submitted text. CRLF counts as two bytes.

```sh
semaprax editor-buffer symbols < demo.spx
semaprax editor-buffer at 64 < demo.spx
semaprax editor-buffer rename demo.helper compute < demo.spx
```

* `symbols` returns `functions` and `calls` in source order. Each function
  has `id`, `name`, `start` and `end`. Each direct call has `caller` and
  `target` stable IDs and `start` and `end` enclosing just the callee name.
  Repetitions and uses in preconditions and postconditions count separately.
* `at OFFSET` takes a decimal byte offset. Its `match` is null outside these
  names, including EOF, comments, ID strings and unrelated local bindings.
  A match contains the `function` declaration row, the selected `call` row
  (null at the declaration) and `uses` counting all direct call sites.
  Positions beyond EOF or inside a UTF-8 scalar fail.
* `rename ID NAME` returns `target`, old `name`, `replacement`, ascending
  `edits` with `start` and `end`, and `candidate_sha256` over the exact
  resulting bytes. Apply edits from the end or reconstruct by concatenating
  untouched slices and the replacement. The compiler compares every range and
  replacement against semantic patch preflight at the input revision with
  `require no-new-effects`. Collisions, capture, renaming `main`, choosing
  `main` and unchanged names fail. The replacement must match
  `[a-z_][a-z_0-9]*`, pass the language checks and fit 128 bytes.

The profile covers verified standalone functions with explicit IDs and direct
calls. Types declared in the module, imports, interfaces, protocols, agents,
implementations, generics, closures, function references, indirect calls and
sites without an exact matching identifier token are outside this profile.
Bounds are 1 MiB per input and candidate, 4,096 functions, 32,768 calls,
256 bytes per ID, 128 bytes per function name and 16 MiB per response.
Rename also caps the product of token and edit counts at 8,000,000.
A bad operation, arity or non-decimal offset exits 2. Invalid source,
unsupported profiles, bad positions and refused edits exit 1 without a
successful projection. Consumers must check the process status.

No operation writes source or acquires workspace authority. The VS Code
providers require a trusted standalone document, check the operation and
source hash, translate ranges to UTF-16 and discard stale responses. Rename
compares its edits to the complete index and reconstructs the candidate hash
before returning a workspace edit. Revalidate the snapshot before applying
any preview. A preview has no authority over a later revision.
