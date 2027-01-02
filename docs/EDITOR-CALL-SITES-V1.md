# Checked standalone call sites

Status: Command reference.

Audience: editor and language server developers.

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
semaprax editor-buffer at-batch 64 0 64 < demo.spx
semaprax editor-buffer rename demo.helper compute < demo.spx
```

* `symbols` returns `functions` and `calls` in source order. Each function
  has `id`, `name`, `start` and `end`. Class method rows additionally
  carry `owner` (the declaring class ID) and `renamable` (whether a
  single-method preview can be requested). Each direct call has `caller` and
  `target` stable IDs and `start` and `end` enclosing just the callee name.
  Repetitions and uses in preconditions and postconditions count separately.
* `at OFFSET` takes a decimal byte offset. Its `match` is null outside these
  names, including EOF, comments, ID strings and unrelated local bindings.
  A match contains the `function` declaration row, the selected `call` row
  (null at the declaration) and `uses` counting all direct call sites.
  Positions beyond EOF or inside a UTF-8 scalar fail.
* `at-batch OFFSET...` takes 1 to 64 decimal byte offsets on one snapshot.
  The compiler builds the checked index once and returns one source digest.
  Pair the offsets with `projection.matches` in order. Each element is the
  corresponding `at` result's `match` value, including nulls. Repeated
  offsets repeat the result. A single invalid offset rejects the entire
  request without emitting a partial answer.
* `rename ID NAME` returns `target`, old `name`, `replacement`, ascending
  `edits` with `start` and `end`, and `candidate_sha256` over the exact
  resulting bytes. Apply edits from the end or reconstruct by concatenating
  untouched slices and the replacement. For free functions the compiler compares every range and
  replacement against semantic patch preflight at the input revision with
  `require no-new-effects`. Collisions, capture, renaming `main`, choosing
  `main` and unchanged names fail. The replacement must match
  `[a-z_][a-z_0-9]*`, pass the language checks and fit 128 bytes.

The profile covers verified standalone functions and class methods with
explicit IDs and direct calls. Up to 4,096 classes and records with explicit
IDs and no invariants are admitted. Method indexing follows up to 64 parent
edges from each declaring class. Other user-defined types, imports,
interfaces, protocols, agents, implementations, generics, closures, function references, indirect calls and
sites without an exact matching identifier token are outside this profile.
Bounds are 1 MiB per input and candidate, 4,096 functions, 32,768 calls,
256 bytes per ID, 128 bytes per function name and 16 MiB per response.
Rename also caps the product of token and edit counts at 8,000,000.

For `child.step().get()`, each source expression has an exact method token.
The compiler pairs both expression bounds with the checked HIR call to
recover the actual callee. This distinguishes repeated starting offsets,
inherited methods, calls to `super` and equal spellings on unrelated classes.
Missing or unmatched method sites refuse the whole projection. The same
pairing supplies `at`, `at-batch` and the grouped `calls` queries.

Method rename uses a separate, read-only preview. It rechecks and resolves
the entire candidate after replacing the declaration and only calls bound
to its ID. It requires the same declaration identities, unchanged names
outside the target, identical class ownership and override memberships, and
the same ordered caller and callee IDs. Both sides of an override relation
are ineligible for a single-method rename. A new override, even without
callers, also refuses. A true `renamable` flag cannot preapprove a particular
replacement. The preview adds no semantic patch operation or file authority.
The [method tests](../tests/projections/editor_buffer/methods.rs) exercise
these checks on unsaved input.
A bad operation, arity or non-decimal offset exits 2. Invalid source,
unsupported profiles, bad positions and refused edits exit 1 without a
successful projection. Consumers must check the process status.

No operation writes source or acquires workspace authority. The VS Code
providers require a trusted standalone document, check the operation and
source hash, translate ranges to UTF-16 and discard stale responses. Rename
compares its edits to the complete index and reconstructs the candidate hash
before returning a workspace edit. Revalidate the snapshot before applying
any preview. A preview has no authority over a later revision.

## Incoming and outgoing calls on an unsaved buffer

Use `calls` when you know one stable ID. Use `calls-at` when you have a
decimal UTF-8 byte offset inside a function declaration name or a callee
name. It selects the same function as `at OFFSET` and returns the same
page as `calls` on that function's ID. At a call, both directions refer
to the callee. Select the caller's declaration for its outgoing calls.
The [compiler](../src/editor_sites.rs) checks and indexes the submitted
buffer once per page, with the same scope restrictions as `symbols`.
No language server, file name or saved project is required.

```sh
semaprax editor-buffer calls-at 64 incoming 2048 < demo.spx
semaprax editor-buffer calls demo.helper incoming 2048 < demo.spx
semaprax editor-buffer calls app.main outgoing 2048 < demo.spx
semaprax editor-buffer calls app.main outgoing 4096 "$cursor" < demo.spx
```

Both commands return `operation` equal to `calls` in the usual `source_sha256` envelope.
For an illustration, suppose the function `app.main` calls `demo.helper`
twice. The projection for the first command could be

```json
{"schema":"semaprax.calls.v1","id":"demo.helper","direction":"incoming",
 "neighbors":1,"sites":2,"offset":0,"next":null,
 "groups":[{"id":"app.main","sites":[[199,205],[210,216]]}]}
```

- `incoming` selects the given callee and groups by caller. `outgoing`
  selects the given caller and groups by callee. Recursion gives a
  self-edge in both directions. Each site is the half-open UTF-8 byte
  range of the **callee name** in the submitted text.
- `neighbors` and `sites` count the distinct neighbors and all matching
  calls across every page. A checked declaration with no matching calls
  returns two zero counts, an empty `groups` array and a null `next`.
- Groups follow the first call to each neighbor in source order. Sites
  within each group also follow source order. Interleaved repeated calls
  are gathered together. Calls in contracts count just like body calls.
- `offset` counts preceding sites in that grouped order. One neighbor
  can span several pages. Concatenate consecutive groups with the same
  ID and verify that each offset equals the number of sites already
  collected. Stop when `next` is null. A non-null token goes in the
  optional final argument on the next request.
- The [page renderer](../src/cli/editor_buffer/calls.rs) returns the
  longest complete site prefix fitting the decimal byte limit, including
  the outer envelope, cursor and final LF. A last page with a null
  cursor can be shorter than a partial page. The limit can change
  between pages and must lie between 1 and 16,777,216 inclusive.
- Reuse the exact input, ID and direction. The public cursor checksum
  binds the projection version, raw source digest, ID, direction and
  next offset. You may switch between `calls` and `calls-at` if the ID
  stays the same. The cursor detects comment and newline changes too.
  It grants no authority. The compiler recomputes the index each time.

Invalid arity, direction, ID length, numeric offset syntax or numeric
budget exit 2. Invalid or unsupported source, unknown ID, malformed
or stale cursor and a budget too small for a useful page exit 1.
For `calls-at`, a position inside a UTF-8 scalar, outside the input or
without a matching name also exits 1. This includes EOF and comments.
These refusals emit no JSON. A 1 MiB input cap applies before parsing.

The [focused tests](../tests/projections/editor_buffer/calls.rs) compare
the reassembled ranges to `symbols` and check a 40-call fixture with two
interleaved targets. Its single complete `calls` reply must use less than
a third of the bytes of `symbols`. The comparison covers serialized
response bytes only. Each additional page repeats metadata and incurs a
new parse and verification. For many roots consider a single `symbols`
inventory or the [language server](../scripts/editor_lsp/README.md).

## Editor session and direct calls

The [optional session mode](DIAGNOSTIC-WRITER-V1.md#standalone-editor-requests)
accepts `{"symbols":"module demo; ..."}` on a single LF-terminated line.
Its source limit is 256 KiB and its response limit is 4 MiB including LF.
The server checks the operation and digest, every function against the
ordered declaration outline, and every call against the caller's extent and
target name bytes. A positive inventory belongs to exactly one live document
snapshot. A rename still obtains a fresh inventory and runs the applicable
free-function or method checks.

For checked static implementations and direct class parents or children,
use [the hierarchy query](EDITOR-HIERARCHY-V1.md) on the same source bytes.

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


## Explicit module-group inventory

`check --session-json --editor-json` also accepts one LF-terminated frame
`{"modules":["source one", "source two"]}`. It accepts 2–16 ordered
UTF-8 sources with a combined limit of 256 KiB. No URI or filesystem path is
read. The response has exactly `schema`, `request` and `projection`;
`schema` is `semaprax.editor-modules.v1` and `request` is the SHA-256 digest
of the exact request bytes without the framing LF. A null projection means
the group is unsupported or invalid. An empty verified inventory has three empty arrays.
See [interactive editor requests](DIAGNOSTIC-WRITER-V1.md#standalone-editor-requests)
for framing and session limits.

A successful projection contains `functions`, `calls` and `imports` in
source order by zero-based `doc` and byte offset. Function rows contain
`doc`, `id`, `name`, `start`, `end`, `name_start`, and `name_end`;
`start` and `end` are the function AST span and the name range selects its
identifier. Calls contain `doc`, `caller`, `target`, `name`, `start`, and
`end`; imports contain `doc`, `target`, `name`, `start`, and `end`.
Their ranges select the local call or import alias spelling. All spans are
half-open UTF-8 byte offsets into the indexed source, and IDs are stable
identities. The checked profile admits explicit function imports and direct
calls between nongeneric functions with explicit IDs. Each target has at
most one alias per importing module. The compiler caps the inventory at
4,096 functions, 4,096 imports and 32,768 calls. Names fit 128 bytes and
IDs fit 256. The workspace checker receives canonical in-memory texts under
synthetic slot labels. A 1 MiB formatting budget and a token comparison
that excludes grouping parentheses bound the translation. A missing token
mapping or unresolved identity refuses the entire projection. Comments and
whitespace remain in the original buffers. The adapter validates
source and request binding, identities, name bytes, ranges, call ownership,
imports and ordering before using the report.

For an agent needing only one function's direct neighborhood, supply the
same JSON object to:

```sh
python3 -I -B scripts/editor_lsp/module_context.py --compiler "$SPX" \
  --scratch "$SSD_TMP" --id lib.score --max-bytes 4096 < modules.json
```

The CLI canonicalizes its request, checks a fresh compiler receipt and emits
one LF-terminated array:

```text
["semaprax.compact-modules-neighborhood.v1", request_sha256, source_sha256s,
 functions, calls, imports]
```

Function rows are `[doc,id,name,start,end,name_start,name_end]`, with the
selected ID at index zero and other direct neighbors ordered by document and
source position. Call rows are `[doc,caller_index,target_index,name,start,end]`;
import rows are `[doc,target_index,name,start,end]`. The request digest binds
the canonical JSON without LF, and the source digests bind each input in
order. The compact array uses unpadded base64url for all 32 bytes of
each SHA-256 digest. The compiler receipt keeps its prefixed hexadecimal form. `--max-bytes` includes the final LF and is capped at 4 MiB. An unknown
ID, refused report or insufficient budget fails without partial output.
Neither the receipt nor the compact result grants write authority.

## Module review and checked rename

Group clients default to `semapraxModuleProfile` set to `direct`.
The optional `review` profile sends `{"moduleReview":["source one","source two"]}`
in the same interactive session. It has the same
2–16 ordered buffers, combined 256 KiB source limit, framing and exact
request-digest binding as `modules`. Its receipt has exactly `schema`,
`request`, `projection` and `diagnostics`. The schema is
`semaprax.editor-module-review.v2`. It replaces v1, which had one `target` in
each indirect row. A positive projection has five arrays,
`functions`, `calls`, `imports`, `references` and `indirect`. The first three
retain the shapes above. Each `references` row has `doc`,
`caller`, `target`, `name`, `start` and `end`, with a half-open UTF-8 byte
range. A reference names the local function or import alias. An indirect row
names the local callable variable. It has `targets` and `resolution` in place
of `target`. Each list is ordered by document and source position.

`targets` holds the known provider identities in ascending order:

| `resolution` | Meaning |
| --- | --- |
| `exact` | One target. Every path that supplies a value agrees on it. |
| `possible` | Two or more targets. The list is complete. |
| `dynamic` | The list, which can be empty, may be incomplete. |

The compiler follows immutable locals through aliases, blocks, `if` and `match`
by checked value identity, so a shadowed name does not affect the result. It
does not evaluate conditions or correlate two branches on the same condition.
Callback parameters, mutable locals, call results and values nested more than
128 levels deep are `dynamic`. The target never comes from a matching signature.
Every listed target has a reference in the same caller.

An imported function must first be the whole initializer of an immutable let in
the outer body block. Branches can then select between those locals. The
[workspace cross-check](WORKSPACE-SEMANTIC-GRAPH-V1.md#imported-function-values)
refuses an import named directly inside a branch. Functions of the same module
have no such limit. A group with a closure is refused. The targets
of all indirect rows together are capped at 32,768. Functions and
imports remain capped at 4,096 each, and call and value-site inventory is
bounded by the compiler's 32,768-site limit. Names and IDs retain the 128- and
256-byte limits. The legacy `modules` request and compact context CLI above
retain their three-array direct-call contract; they do not return this review
projection.

A successful review has an empty `diagnostics` array. A refused projection is
null and can include up to 16 diagnostic objects with exactly `doc`, `code`,
`message`, `start` and `end`. A document index or byte span can be null when
it cannot be bound to an original buffer. Messages are bounded and internal
slot paths are replaced with buffer labels. The adapter checks the request,
source bytes, row identities, ownership, spelling and ranges before use. It
publishes mapped errors on the identified buffer and retains a group-state
message when the group cannot provide navigation. Unsupported profiles can
also refuse without a specific compiler diagnostic.

Group semantic tokens cover function declarations, import aliases, direct
calls, references and admitted indirect-call variables. Function AST spans
support selection and multiline folding ranges. Result IDs and hierarchy
items are bound to the current group snapshot. A peer change invalidates prior
hierarchy items and prevents reuse of a token delta against an incompatible
peer snapshot.

At an indirect call, `textDocument/definition` returns one location for `exact`,
a list for `possible` and `null` for `dynamic`. Hover lists up to 16 known
targets of the last two and says when the target is dynamic. References,
highlights and call hierarchy include each indirect call under all its known
targets. A dynamic call can therefore reach functions they do not show.

Status: implemented in the working tree. The
[CLI regression](../tests/projections/diagnostic_pages/callback_targets.rs) and the
opt-in [LSP regression](../scripts/editor_lsp/test_computed_targets_live.py) are
the executable checks for this behavior.

A group rename starts from the checked review inventory. Renaming a provider
changes its declaration, local uses, and identically named imports and their
uses. Custom aliases are preserved; selecting one instead renames that alias
and its local direct calls and references. Indirect-call variables are not
edited, and a rename requested on one is declined at every resolution. A rename
of the function itself needs no call target, since each edit is a checked
spelling of its identity. A new name that a local would capture changes the
inventory and is refused. The adapter refuses `main`, unchanged or invalid names, collisions,
stale groups and uncertain results. It constructs all affected buffers,
rechecks them as one group, and compares the complete shifted inventory before
returning a versioned LSP `documentChanges` edit for each touched buffer. The
editor remains responsible for applying edits against the matching versions.

For a checked provider rename without LSP, pass the same `modules` JSON input
to `scripts/editor_lsp/module_rename.py` with absolute `--compiler` and
`--scratch` paths, `--id`, `--name` and `--max-bytes`. The CLI uses the review
profile unless `--direct-only` is supplied. The chosen profile applies to
both original and candidate. The standard LF-terminated result is

```text
["semaprax.module-rename.v1", source_sha256s, candidate_sha256s,
 target_id, replacement, edits]
```

Digest arrays contain full `sha256:`-prefixed lowercase hexadecimal digests
in input order. Each edit is `[doc,start,end,replacement]` over original bytes,
sorted by document and offset. The final LF counts toward the 4 MiB maximum
and requested byte budget. An unsupported group, invalid candidate, stale or
unknown ID, collision or insufficient budget exits without partial output.
The CLI does not open source files or apply edits.

### Packed rename plans

Add `--packed` to retain two ordered group digests and store each
replacement and consumed width once. The result includes a final LF.

```text
["semaprax.rename-offsets.v1", before, after, target_id, replacement,
 width, [[doc, offset, ...], ...]]
```

Compute each digest over the ordered JSON array of decoded source strings,
encoded as UTF-8 with no whitespace outside strings, no ASCII escaping of
Unicode, and no LF. Use the same JSON escaping as `wire.compact`. Encode
all 32 SHA-256 bytes as unpadded base64url. Verify `before` against the
exact original set. For each slot, replace `[offset, offset + width)`
at the ascending absolute byte offsets, working from right to left.
Verify `after` over the complete reconstructed set before using any candidate.
Edits exclude unrelated documents. The digests bind them too.

## Call assistance in explicit groups

The [stdio adapter](../scripts/editor_lsp/README.md#call-assistance) advertises
three methods when `semapraxModules` is configured. The effective profile
is fixed at initialization. A missing, rejected, changed or blocked member
invalidates the projection. Unavailable help returns `null` and unavailable
lists return `[]`. A standalone session does not advertise these methods.

The compiler supplies the direct call, declaration, owner, import alias,
stable target and original byte ranges. The adapter reads explicit parameter
names and scalar spellings in the checked declaration. This display layer
accepts `i64`, `i32`, `u8`, `usize`, `char`, `bool`, `f32` and `f64` with
parameter names through 128 bytes and an explicit result. It never uses a
name match to infer the target. For argument lists it treats quoted literals
and line comments as opaque, pairs parentheses, brackets and braces (depth
through 1,024), and counts only the current level's commas. It omits
angle-bracket ambiguity, trailing argument commas and arity mismatches.
A recognized nested list with an unsupported signature masks its parent.
Only direct calls have assistance, including in the optional review profile.

- `textDocument/signatureHelp` selects the innermost matching list, including
  its parentheses. The label uses the visible name, documentation carries the
  stable provider ID, and the zero-based active slot advances at a separating
  comma. An empty list omits `activeParameter`.
- `textDocument/inlayHint` returns parameter labels with kind 2 at argument
  starts in the half-open requested range, in position order. More than
  4,096 matching hints refuses the list. Neither commands nor edits are sent.
- `textDocument/completion` accepts a position on the checked direct name or
  immediately after it. The adapter considers at most 4,096 local declarations
  and explicit import aliases, sorts by visible name, excludes the current
  target and requires identical ordered parameter types and result. It tries
  at most the first 16 matches. Each candidate replaces one complete token,
  passes the same compiler profile, and must reproduce the expected shifted
  inventory including the new target. This checks binding and type acceptance.
  The two functions may compute different results or have different contracts.
  The editor decides whether to apply the single `textEdit`.

### Batched argument context

`scripts/editor_lsp/call_context.py` consumes one UTF-8 JSON object with
exactly `modules` and `queries` on stdin (through 2 MiB). The direct module
inventory bounds above apply. Each of 1–128 queries is `[doc,offset]` in
original UTF-8 bytes at a valid position within a supported argument list.
All queries share one direct inventory. The output is compact JSON and
one LF, counted together against `--max-bytes` (1–4,194,304). Any failed
query, rejected group or budget overflow refuses the entire response,
with nonzero exit and empty stdout.

```text
["semaprax.call-context.v1", binding, providers, calls, answers]
provider = [id, doc, name_start, name_end, [[parameter, type], ...], result_type]
call     = [doc, start, end, visible_name, open, close, argument_starts, provider_index]
answer   = [call_index, active_parameter_or_null]
```

`binding` is full SHA-256 in unpadded base64url over the exact stdin bytes,
including any terminal newline. Providers and calls are interned in order of
first query. Answers preserve request order and duplicates. Indices and offsets
are zero-based. Name spans are half-open. `open` and `close` point directly
at the delimiters. Empty calls have a null active parameter. Consumers must
match the request digest before using spans. No digest authorizes an edit.
