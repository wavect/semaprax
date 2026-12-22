# Checked hints for a range of unsaved source

Status: Editor guide.

Audience: editor and language server developers.

Use `semaprax editor-buffer hints <start> <end> <max-bytes>` to inspect
inferred locals, call arguments and variant constructors in one pass over
a verified standalone module. Supply the entire UTF-8 module on stdin.
For example, the following selects the full buffer.

```sh
bytes=$(wc -c < demo.spx | tr -d '[:space:]')
semaprax editor-buffer hints 0 "$bytes" 8192 < demo.spx
```

An editor can supply the visible interval instead. The compiler checks
the entire source, even for an empty interval. The operation reads no
project paths and returns no edits. The existing
[group signature and argument assistance](EDITOR-CALL-SITES-V1.md#call-assistance-in-explicit-groups)
remains a separate route for explicitly supplied groups of modules.

## Interpreting a reply

A successful reply is one LF-terminated JSON object in the
`semaprax.editor-buffer.v1` envelope. Check `operation` for `hints` and
`source_sha256` for `sha256:` followed by the lowercase hexadecimal SHA-256
of the submitted bytes. Discard the result if the live document differs.

The projection contains `schema` equal to `semaprax.hints.v1`, the requested
`start` and `end`, and a `hints` array in ascending span order. Each row
includes `kind`, `owner` (the current function's explicit stable ID),
`start` and `end`. Other fields depend on the kind.

| Kind | Source range | Additional fields |
| --- | --- | --- |
| `let` | Authored binding name | `name`, `binding`, `mutable`, `type`, `ownership` |
| `argument` | Complete argument expression, including nested calls | `target`, `index`, `name`, `ownership` |
| `case` | Case name token following `::` | `variant`, `case`, `name` |

Local `binding` is the compiler's value ID for this revision. Use the
source digest and owner with it. The `type` is the checked HIR identity
key, such as `i64` or `bool`. Nominal keys encode declaration identities
and type arguments. Use them for identity comparisons within this
projection. They need not be valid source annotations. Explicitly typed
locals, statement normalization temporaries and assignments get no
inferred declaration label.

An argument's `target` is the called function's stable ID, `index` is
zero-based, and `name` comes from its resolved parameter. The `ownership`
label identifies the checked binding or parameter mode, one of `value`,
`own`, `borrow` or `shared`. A call in a precondition or postcondition
uses the owner of the containing contract. The same call in a function
body has the same target identity.

A constructor's `variant` and `case` are distinct stable IDs. Even if two
variants use the same case spelling, the pair identifies the actual
declaration. For declaration positions use the
[checked outline](EDITOR-CALL-SITES-V1.md#checked-declaration-outline).
The source still needs the ordinary variant qualifier.

## Selection and limits

Both endpoints are zero-based UTF-8 byte offsets on scalar boundaries,
with `0 ≤ start ≤ end ≤ input length`. CRLF contributes two bytes.
A row is included exactly when its first byte lies in the half-open
interval. It retains its whole source span even when the end falls
outside the interval. This lets adjacent windows be concatenated without
duplicating a row. A nested call used as an argument can contain other
argument hints.

The [renderer](../src/cli/editor_buffer/hints.rs) joins parser-authored
sites with checked HIR facts by span within each function. The supported
profile covers explicitly identified top-level monomorphic functions,
local records and variants with explicit type and case IDs. Only direct
calls to local functions and constructors of local variants receive those
labels. Compiler intrinsics, prelude constructors, pattern arms, record
fields and indirect references have no such labels. Imports, interfaces,
protocols, agents, classes, resources, generic declarations, closures
and indirect invocations are outside this standalone profile.

Bounds are 256 KiB of input, 4,096 functions and 4,096 hints in the
requested range. Function, type and case IDs are limited to 256 bytes.
Displayed names are limited to 128 bytes and selected binding IDs and
type keys to 1,024 bytes each. The requested byte limit covers the entire
response including LF. Use decimal arguments and a budget of 1 through
16,777,216 bytes. Missing, extra or nonnumeric arguments and invalid
budgets exit 2. Invalid source, unsupported profiles, bad byte positions
or a response that cannot fit exit 1. Neither refusal emits partial JSON.
Use a smaller interval or a larger budget for a dense region.

The [focused tests](../tests/projections/editor_buffer/hints.rs) cover
source drift boundaries, exact sizes, distinct same-spelled cases and
locals, mutable bindings, generated statement temporaries, borrowed
parameters, nested calls and contracts. A seven-hint fixture compares
the complete reply to the canonical semantic graph for the same program.
That comparison measures response bytes only. The graph contains
additional compiler facts outside the hint vocabulary.
