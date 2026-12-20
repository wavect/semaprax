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

## Editor session and direct calls

The [optional session mode](DIAGNOSTIC-WRITER-V1.md#standalone-editor-requests)
accepts `{"symbols":"module demo; ..."}` on a single LF-terminated line.
Its source limit is 256 KiB and its response limit is 4 MiB including LF.
The server checks the operation and digest, every function against the
ordered declaration outline, and every call against the caller's extent and
target name bytes. A positive inventory belongs to exactly one live document
snapshot. A rename still obtains its own inventory and patch preflight.

## Checked declaration outline

`semaprax editor-buffer outline` takes no arguments and reads one standalone
UTF-8 source buffer from stdin. It parses and resolves the module before
emitting the usual source-digest-bound `semaprax.editor-buffer.v1` envelope,
with `operation` equal to `outline`. Its projection has exactly this shape:

```json
{"schema":"semaprax.outline.v1","declarations":[
  {"id":"app.main","name":"main","kind":"function",
   "start":0,"end":10,"name_start":3,"name_end":7,"children":[]}
]}
```

The numbers above illustrate the fields only; real offsets always refer to the
exact submitted bytes. `id` is the explicit stable identity. `start` and `end`
are the AST declaration span, and `name_start` and `name_end` enclose its exact
identifier token. Both are zero-based, half-open UTF-8 byte ranges. Declaration
spans follow the parser's AST, so they do not necessarily include preceding
`@id` attributes; a record's AST span ends at its closing brace and does not
include subsequent invariant clauses. Each name span is contained in its
node, each child span is contained in its parent, and siblings are sorted by
source position without overlap.

Top-level kinds are `function`, `record`, `variant`, `class`, `resource`,
`interface`, and `protocol`. Records and classes contain `field` children;
classes also contain `method` children. Variants contain `case` children,
which can contain payload `field` children. Interfaces contain `import`
children and protocols contain `requirement` children. Generic functions are
included. Resource lifecycle declarations are not outline nodes, but any
lifecycle identity must be explicit, bounded and unique along with node IDs.
The outline is a declaration view; it does not provide call sites or rename
edits, and it does not extend the narrower `symbols`/`at`/`rename` profile.

The input limit is 262,144 bytes, the output limit is 16 MiB including the
final LF, and at most 4,096 outline nodes are admitted. IDs are nonempty and
at most 256 bytes; names are nonempty and at most 128 bytes. Every outlined
declaration needs an explicit, unique ID and an exact identifier-token span.
Selected Rust imports require an authenticated index and are refused here.
Module uses, agents, protocol implementations and session protocols are outside
this profile. Invalid UTF-8, parse or HIR failures, absent or duplicate IDs,
unsupported constructs, invalid or overlapping spans, and exceeded limits
exit 1 without a successful projection. Invalid operation arguments exit 2.
The operation does not read or write a source file or acquire workspace
authority.
