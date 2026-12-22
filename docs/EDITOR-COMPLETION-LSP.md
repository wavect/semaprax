# Signature help and checked argument edits in an unsaved file

Status: Editor guide.

Audience: editor and language server developers.

The [SEMAPRAX language server](../scripts/editor_lsp/README.md) offers
`textDocument/signatureHelp` and `textDocument/completion` for a missing
argument in a standalone module. No project configuration is needed.
Signature help advertises `(` and `,` as triggers. Invoke completion at
the same position to see examples that the compiler checked against
the whole buffer.

## An inherited method

Here `▏` marks the cursor. Remove the marker before opening this buffer.

```text
module demo;
@id("base") class Base {
    @id("base.x") x: i64,
    @id("base.add") fn add(self: Base, left: i64, right: i64) -> i64 {
        self.x + left + right
    }
}
@id("child") class Child : Base { @id("child.y") y: i64, }
@id("app.main") fn main() -> i64 {
    let c = Child { x: 1, y: 2 };
    c.add(1, ▏
}
```

After `initialize`, `initialized` and `textDocument/didOpen`, send the
following parameters for either request. Use the same URI and version
supplied at open.

```json
{"textDocument":{"uri":"untitled:demo","version":1},"position":{"line":10,"character":13}}
```

Signature help reports `add(left: i64, right: i64) -> i64` with
`activeParameter` equal to 1. Its documentation identifies the selected
method `base.add`, the receiver `child` and the declaring class `base`.
The active index counts visible arguments. The receiver occupies a
separate slot in the compiler's checked call. A call through `super`
identifies the selected ancestor and the enclosing receiver.

The completion item inserts `0)` at the cursor. It leaves the original
bytes on either side intact. For a qualified variant prefix such as
`pick(First::Re▏)` the label can show `First::Ready {}` while the edit
inserts just `ady {}`. Every suggestion uses a plain-text `textEdit` of
zero width. The server sends no command, snippet or additional edit.

These values are examples. Review them before accepting an edit. A
well-typed example can give an incorrect result or violate a runtime
contract. The server neither executes the program nor writes the file.

## Bounds and freshness

The [adapter](../scripts/editor_lsp/completion.py) maps a negotiated
UTF-8 or UTF-16 position to an exact byte boundary in the current
accepted snapshot. It uses the configured local compiler's
[`editor-buffer complete`](EDITOR-COMPLETE-V1.md) route with a
65,536-byte reply budget. The compiler selects the checked declaration
and verifies the edited program for each option. The adapter checks the
envelope, original digest, cursor, signature shape and the entire option
list. It reconstructs and hashes each proposed buffer and admits only
the supported literal and variant insertions. One malformed option
suppresses the entire answer.

A document retains at most one successful result for a particular
epoch, version, source digest and byte offset. The two requests can
share that result. Moving the cursor to another valid offset evicts it.
A changed, closed or blocked snapshot cannot reuse it. If the editor
supplies a version, it must match. The client should discard responses
after an intervening edit.

Unsupported positions, unresolved receivers, unrelated type errors
and oversized replies yield `null` signature help and an empty
completion list. The [compiler bounds](EDITOR-COMPLETE-V1.md) apply,
including at most 32 visible parameters and 12 distinct insertions.
This operation requires a missing argument or a supported variant
prefix. For documents belonging to an explicitly configured
[module group](../scripts/editor_lsp/README.md#explicit-module-groups),
the existing cross-file assistance still operates on checked calls.
Standalone buffers do not enable module-group inlay hints.

[Adapter regressions](../scripts/editor_lsp/test_completion.py) cover
receipts and cache invalidation. The [stdio regression](../scripts/editor_lsp/test_completion_live.py)
exercises both encodings, CRLF, astral characters, unrelated methods
with the same name, inherited and parent calls, and dropped changes.
