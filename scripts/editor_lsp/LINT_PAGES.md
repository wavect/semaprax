# Read a page of checked editor findings

Start the [standalone language server](README.md) with `--lint-review`.
After synchronizing a document, send a `semaprax/lintReview` request for
the exact version you hold. The server reads the retained [checked lint
review](../../docs/LINT-V1.md#checked-review) for the open buffer. A page
request runs no compiler, opens no source paths and offers no edits.

```json
{
  "jsonrpc": "2.0",
  "id": 7,
  "method": "semaprax/lintReview",
  "params": {
    "textDocument": {"uri": "untitled:example.spx", "version": 4},
    "function": "app.compute",
    "code": "SPX-LINT009",
    "limit": 4,
    "maxBytes": 2048
  }
}
```

Only `textDocument` is required. It contains exactly the URI and integer
version. Known optional fields are listed below. Omit unused fields.

| Field | Meaning |
| --- | --- |
| `function` | Exact persistent function ID present in this review. An implicit ID cannot be selected. |
| `code` | One exact rule from `SPX-LINT001` through `SPX-LINT012` or `SPX-LINT014` through `SPX-LINT021`. |
| `code` | One exact rule from `SPX-LINT001` through `SPX-LINT018`. |
| `limit` | At most this many items per page. Integer from 1 to 64, default 16. |
| `maxBytes` | Budget for the compact UTF-8 JSON result object, including metadata and cursor. Integer from 1 to 1,048,576, default 4,096. JSON-RPC envelope, framing and error replies are separate. |
| `cursor` | Opaque non-null `nextCursor` returned on the previous page. |

The result includes the document `version` and `source` digest. The
whole-buffer fields `total`, `compilerWarnings`, `complete` and `incomplete`
give the lint total, ordinary compiler warning count, coverage flag and
number of functions with an implicit identity or skipped usage analysis.
An empty match can still have incomplete coverage.

Both filters apply together. `matched` and `counts` describe all matching
findings and their frequencies by rule across pages. Each entry in
`items` gives the `function`, `code`, `subject` and half-open LSP `range`
in the negotiated position encoding. Repeated occurrences keep their
source order and separate ranges.

Stop when `nextCursor` is null. Otherwise repeat the request with the
same selectors and the returned cursor. You may adjust either budget.
A cursor belongs to one connection, URI, document generation, encoding
and filter combination. An edit or reopen invalidates it even if the
source bytes recur. Editing another buffer leaves it valid.

| JSON-RPC error | Recovery |
| --- | --- |
| `-32602` | Correct invalid parameters, malformed cursor or unknown selector. |
| `-32801` | Refresh the synchronized document version and restart without the stale cursor. |
| `-32803` | If the envelope or next finding cannot fit, increase the byte budget and retry at the same position. If the review is unavailable, inspect compiler diagnostics and synchronize valid source first. |

A nonfinal success always includes at least one finding. The server never
splits a finding or silently skips one to fit a smaller page.
