# Review lint in a synchronized standalone buffer

Start the [stdio adapter](README.md) with `--lint-review` or use the
[resident checker](INTERACTIVE.md) with `--resident-lint`. Both support
the same profiles, methods and checked edits.

```sh
python3 -I -S -B "$REPO/scripts/editor_lsp/server.py" \
  --compiler "$SPX" --scratch "$SSD_TMP" --lint-review
```

Supply absolute paths, a stable trusted compiler and private scratch
storage. The host switch is incompatible with `--project` and client
module groups. The server treats each document URI as an opaque key.
It never opens that URI, executes the program or applies a suggested edit.

## Which profile to use

- For interactive fixes, enable `workspace.workspaceEdit.documentChanges`.
  Use normal push diagnostics or full diagnostic pulls.
- For read-only editors, the [compact pull profile](README.md#pull-diagnostics)
  keeps diagnostic prose and ranges. It omits the data needed by edits.
- For a lint-only client, initialize as below. The profile keeps sync,
  document and workspace pulls, and the three lint requests. Other editor
  requests are unavailable. Full pulls remain available for evidence or an
  explanation of compiler errors. This profile requires the host switch
  and pull support, and refuses versioned edit negotiation.

```json
{
  "capabilities": {"textDocument": {"diagnostic": {}}},
  "initializationOptions": {"semapraxDiagnosticProfile": "lint"}
}
```

The server advertises `semapraxLintLinesProvider`, `semapraxLintReviewProvider`
and `semapraxLintDeltaProvider` under `capabilities.experimental`. All three
methods require `textDocument` with the open URI and integer version.
Use the same ordered connection. Drop responses if the buffer changes,
closes or reopens. Invalid parameters yield `-32602`, stale versions or
blocked buffers `-32801` and missing evidence or insufficient budgets `-32803`.
A disabled method returns `-32601`.

## How to read results

```json
{"jsonrpc":"2.0","id":4,"method":"semaprax/lintLines","params":{"textDocument":{"uri":"untitled:example.spx","version":2},"maxBytes":1024}}
```

`semaprax/lintLines` returns `version`, `compilerWarnings`, `incomplete` and
`items`. Every item is `[start,end,category]`. Use these half-open UTF-8 byte
offsets with the retained source even when the editor uses UTF-16. The
array length gives the total number of findings. The optional `maxBytes`
limits the compact UTF-8 result object, excluding its JSON-RPC envelope.
It defaults to 16,384 and accepts 1 through 65,536. An undersized request
fails as a whole. Use [paged review](LINT_PAGES.md) for negotiated editor
ranges, function IDs, subjects, per-rule counts and filtered retrieval.

```json
{"jsonrpc":"2.0","id":5,"method":"semaprax/lintDelta","params":{"textDocument":{"uri":"untitled:example.spx","version":2},"previousVersion":1}}
```

The server compares only the current and immediately preceding synchronized
reviews. An intervening error, blocked update, failed analysis or close
breaks the chain. Version numbers can skip. `before` and `after` bind both
source snapshots. The response includes both versions, `compilerWarnings`
in chronological order, `counts` of added, removed, retained and dropped
occurrences, and counts of added and removed functions. As in the
[standalone policy](../verification_audit/LINT_DELTA.md), `passed` requires
complete coverage, no removed function and no added finding. Ordinary
compiler warnings have their own count. Two occurrences sharing a
function, rule and subject may exchange places without changing the total.

## Verification and quick fixes

With `--lint-review` ordinary checking runs on every accepted update. Errors suppress the
advisory pass. A valid snapshot receives a [checked review](../../docs/LINT-V1.md#checked-review)
from one additional compiler process in a private directory. Only an
identical replacement in the same synchronized document can reuse the
last successful lint analysis. It still gets a fresh publication and
edit generation. Reads of the retained review start no processes.
A save with matching text keeps the snapshot. A mismatched save blocks it.

Warnings retain compiler codes, exact spans, source digest, version and a
connection-local `lintEpoch`. `SPX-LINT-INCOMPLETE` signals an implicit ID
or unsupported usage analysis. `SPX-LINT-UNAVAILABLE` means the compiler
could not supply a valid bounded review. Neither is evidence of clean code.

For `textDocument/codeAction` echo the original full diagnostics, use a
range covering each selected finding and allow `quickfix`. For 001 and
003 select the complete mechanically eligible batch. For 002 select
the single read warning for a [coordinated rename](../../docs/LINT-RENAME-V1.md).
The adapter checks the plan against the selected spans, reconstructs all
edits, and requires exact agreement with a fresh compiler preview. A
manual, stale, partial or ambiguous selection yields no lint edit. Each
successful answer contains one versioned document change. Apply it only
after review and resynchronize to obtain a new checked result.
