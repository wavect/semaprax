# Inspect checked function contracts from an editor

Status: Editor guide.

Audience: editor and language server developers.

Start the [language server](../scripts/editor_lsp/README.md) with a host-selected
[manifest](EDITOR-PROJECT-LSP.md) and `--project-contracts`.

```sh
python3 -I -S -B "$REPO/scripts/editor_lsp/server.py" \
  --compiler "$SPX" --scratch "$SSD_TMP" \
  --project "$REPO/examples/calculator-project/semaprax.toml" --project-contracts
```

The flag works with `--project-wide` and `--project-session`. The host can
omit it to keep the smaller project snapshot and name-and-ID hover. Client
initialization options cannot enable contract access.

## Read the provider's contract at a call

In `src/app.spx`, hover over `divide` in `divide(4, 2)`. The range is the
selected call token. The default plaintext comes from the declaration in
`src/core.spx` and ends before the body. The last two lines identify the
target and describe the check.

```text
fn divide(left: i64, right: i64) -> i64
    requires right != 0

calculator.divide
Project checked. Proof not requested.
```

The compiler checked the project, including open changes. This request
does not run a prover or execute code. It gives no guarantee that a
particular call satisfies its preconditions or the implementation meets
its postconditions.

## Read exact clauses

When `initialize` returns `capabilities.experimental.semapraxContractProvider`
set to `true`, send `semaprax/contract` with the same parameters as hover.
For the unmodified calculator, the following parameters select the import
alias. Replace the file URI with the exact URI of `src/app.spx`.

```json
{"textDocument":{"uri":"file:///path/to/src/app.spx"},"position":{"line":2,"character":63}}
```

The declaration name, quoted persistent ID, imported ID, import alias and
direct call resolve to one provider. Closed sources need no `didOpen`.
Omit `textDocument.version` for closed files. When supplied it must match
the current open buffer.

The result uses `semaprax.editor-contract.v1`.

| Field | Meaning |
| --- | --- |
| `target` | Persistent declaration ID, such as `calculator.divide` |
| `project_revision` | Checked revision including unsaved edits |
| `source_sha256` | `sha256:` followed by the lowercase hex digest of the complete provider source |
| `declaration` | LSP location of the provider name |
| `header` | Exact `text` and `range` from the compiler's declaration start up to, excluding, the opening body brace, including trailing whitespace |
| `clauses` | Source-ordered objects with `phase` (`requires` or `ensures`), zero-based `ordinal` within the phase, expression `text` and `range` |
| `status` | `project_checked` |
| `proof` | `not_requested` |

Header and clause ranges belong to `declaration.uri`. Ranges use the
negotiated UTF-8 or UTF-16 position encoding and exclude the endpoint.
The example returns one `requires` expression, `right != 0`, with ordinal
zero. A function without clauses returns an empty list.

## Freshness and bounds

The host asks the compiler for `--editor-project --contracts`. The
adapter checks the complete parallel inventory against the checked
declarations, source boundaries and phase order. Each request
reauthenticates the disk revision and checks any changed open members.
A rejected overlay, stale document version, blocked member or invalid
snapshot suppresses results. Closing an unsaved provider restores the
authenticated disk contract on the next successful lookup.

The custom request returns `null` outside the selected project or away
from a supported site. With the feature disabled the server returns
JSON-RPC error `-32601`. Project hover and structured contracts each have
a 65,536-byte compact JSON result limit. For clients that prefer
[Markdown](../scripts/editor_lsp/README.md#client-preferences), the
server also checks the size including the code fence. An oversized result returns
`null` so clients never see a truncated condition.

[Boundary tests](../scripts/editor_lsp/test_project_contracts.py) exercise
invalid reports, Unicode positions, profile isolation and size limits.
[Stdio tests](../scripts/editor_lsp/test_project_contracts_live.py) follow
a closed provider through an unsaved edit, rejection and discard.
