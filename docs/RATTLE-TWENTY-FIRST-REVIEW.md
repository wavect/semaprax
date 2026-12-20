# Short edit replies with retrievable evidence

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Previous review](RATTLE-TWENTIETH-REVIEW.md) · [JSON-RPC contract](PERSISTENT-SEMANTIC-SERVICE-TRANSPORT-V1.md#brief-replies-and-receipt-recovery) · [Edit-only MCP sessions](PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md#edit-only-sessions)

The last review reduced the request for a shared edit to 111 tokens on a
100-caller Project. Its 1,041-token reply then dominated the exchange.
This pass measures how much a client saves if it needs the next revision
immediately and reads detailed evidence only occasionally.

## What we took from Rattle

[Upstream main](https://github.com/anthropics/rattle/commit/3237c1496bb7566637d2bacf51c67d8c984d4e56)
remained unchanged. We screened 100 recently updated open issues and
100 open PRs, then inspected the six patches linked below. They are
proposals. No upstream change or benchmark result is assumed to have
shipped.

| Finding | Design consequence |
| --- | --- |
| [Issue #161](https://github.com/anthropics/rattle/issues/161) reports that the machine report lost the same values omitted from the human message. [PR #189](https://github.com/anthropics/rattle/pull/189) keeps all reported values while shortening the display. | Compute the complete service receipt first. Return a short acknowledgement only on request, and keep the latest complete result available by exact identity. Leave failure diagnostics unchanged. |
| [PR #201](https://github.com/anthropics/rattle/pull/201) promotes variables and projections whose values a reader cannot easily derive. [Issue #64](https://github.com/anthropics/rattle/issues/64) asks for stable machine-readable diagnostics. | Preserve the new revision, receipt digest and reuse decision as named fields. No interpretation of prose or shortened digest is required. |
| [PR #191](https://github.com/anthropics/rattle/pull/191) separates a public container from the visibility of individual declarations. [Issue #62](https://github.com/anthropics/rattle/issues/62) asks for agent tools. | Limit both discovery and dispatch when the client explicitly selects the edit-only tool set. Test every excluded tool by name. |
| [PR #131](https://github.com/anthropics/rattle/pull/131) checks the last representable bit of a variable-length integer. [PR #174](https://github.com/anthropics/rattle/pull/174) checks count arithmetic before consuming a grammar. | Independently reconstruct the exact domain, eight-byte length and LF-terminated receipt before trusting any cost comparison. Exercise wrong lengths, altered bytes, wrong domains and type changes. |
| [PR #171](https://github.com/anthropics/rattle/pull/171) makes failed cases observable in a test harness. [Issue #31](https://github.com/anthropics/rattle/issues/31) warns about losing exact context. | Reject missing calls and altered replies. Keep both error events, both successful edits, full receipt reads, initialization and discovery observable in the records. |

## Semantics and failure cases

* [#1131](https://github.com/wavect/semaprax/issues/1131) retains the latest
  ordinary core receipt in the [session](../src/semantic_service_transport.rs).
  Lookup checks the active revision and exact receipt digest. The same
  revision can have different receipts after a no-op. A read adds no history
  and never resubmits the edit. The slot does not retain prior Projects.
* [#1132](https://github.com/wavect/semaprax/issues/1132) adds explicit
  brief open, status and byte-edit methods. Clients can recover a lost
  acknowledgement by reading status and then fetching the matching
  receipt. A refused refresh preserves the slot. A newer successful
  refresh replaces it. The service cannot identify a lost attempt from
  status alone or recover a previous process's receipts.
* [#1133](https://github.com/wavect/semaprax/issues/1133) forwards brief
  status, byte edits and full retrieval through [MCP](../src/semantic_service_mcp.rs).
  Both edit tools share an input schema and the same staged admission.
* [#1134](https://github.com/wavect/semaprax/issues/1134) adds an
  [independent verifier](../benchmarks/cross-language-v1/rattle/receipt_identity.py)
  for the ordinary initial work and refresh envelopes. It checks identity
  agreement, the old revision, reuse and the canonical digest. This detects
  inconsistent evidence. An unsigned digest cannot authenticate the machine
  that produced it or prove compiler correctness.

For an audit trail, store each full reply before the next refresh. The
brief projection is useful for a client that normally needs the next
revision and can fetch full evidence before moving on.

## JSON-RPC cost and the price of detail

For [#1135](https://github.com/wavect/semaprax/issues/1135) the
[driver](../benchmarks/cross-language-v1/rattle/brief_refresh.py)
opens two real services on each synthetic Project. It reuses the previous
review's exact edit requests, IDs and preconditions. Both processes see
a malformed change, a successful operand swap, an edit against the stale
initial revision and a successful restoration. A successful brief edit
also triggers separate status and receipt probes. Those probes let us
price recovery and check every full result. They are optional for a
client that retained its acknowledgement.

The [raw record](../benchmarks/cross-language-v1/rattle/local-brief-refresh.json)
contains complete LF-delimited request and reply frames. The ordinary
opening digest and all eight ordinary edit responses matched the prior
captures. All four brief refusals matched their ordinary errors byte for
byte. All four full lookups matched the corresponding ordinary result
including receipts and revision identities. Each lookup has its own RPC ID.

| Callers | Tokenizer | Ordinary edit | Brief edit | Optional lookup | Highest lookups per 100 edits without extra cost |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | `o200k_base` | 1,118 | 239 | 1,139 | 77 |
| 100 | `o200k_base` | 1,152 | 239 | 1,165 | 78 |
| 1 | `cl100k_base` | 1,107 | 239 | 1,125 | 77 |
| 100 | `cl100k_base` | 1,139 | 239 | 1,149 | 78 |

The table includes both directions of the successful operand swap.
For 100 callers on `o200k_base`, 111 request and 1,041 response tokens
became 113 and 126. That saves **79.3%** on the exchange. Starting from the
[earlier full-source request](RATTLE-TWENTIETH-REVIEW.md#request-cost-and-recovery)
with its full receipt, the same change fell from 4,834 to 239 tokens.

A lookup after every such edit costs 1,404 tokens in total, 252 more
than requesting the full receipt directly. The break-even column is a
calculation for 100 copies of the observed edit cost. It is the greatest
integer `k` for which `k × lookup ≤ 100 × (ordinary − brief)`.
It excludes session startup, status probes and refusals. Clients that
usually read every receipt should use the existing full response.

Across the entire 100-caller sequence, including open and both refusals,
the ordinary route used 3,512 `o200k_base` tokens. The brief route used
1,029 without probes, 3,327 with both lookups and 3,637 with both status
reads and both lookups. The last number counts every call made on the
brief connection during measurement.

## The cost of discovering tools

For [#1136](https://github.com/wavect/semaprax/issues/1136) we repeated the
100-caller edit over MCP. The default catalogue grew from 19 to 22 tools.
Even clients using only the original tools pay 264 more `o200k_base`
tokens on a full discovery exchange. That finding led to
[#1137](https://github.com/wavect/semaprax/issues/1137), an explicit
[three-tool session](PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md#edit-only-sessions)
negotiated using the [MCP experimental capability field](https://modelcontextprotocol.io/specification/2025-11-25/schema#clientcapabilities).
No selection is inferred from a client name. Unrelated capabilities leave
the default inventory intact. The server confirms a valid request and
rejects malformed selections before the session is ready.

| MCP session | Discovery alone | Startup including discovery | Edit | Startup + edit | `cl100k_base` startup + edit |
| --- | ---: | ---: | ---: | ---: | ---: |
| Previous binary, full reply | 1,705 | 2,138 | 1,214 | 3,352 | 3,230 |
| Current default, full reply | 1,969 | 2,402 | 1,214 | 3,616 | 3,482 |
| Current default, brief reply | 1,969 | 2,308 | 281 | 2,589 | 2,463 |
| Current edit-only, brief reply | 310 | 681 | 281 | 962 | 945 |

All columns except the last use `o200k_base`. Startup includes
initialization, the initialized notification, listing tools and the first
status exchange. The edit-only session saves **71.3%** on startup plus
one edit versus the previous binary. A full MCP receipt lookup after the
edit adds 1,225 tokens on `o200k_base` and 1,216 on `cl100k_base`.
The edit-only profile suits clients that already have exact source bytes.
Use the default catalogue for queries, transaction validation or changes
to the manifest. Changing profiles requires a new process and loses
unpublished in-memory state.

The [MCP driver](../benchmarks/cross-language-v1/rattle/mcp_refresh.py)
checks the previous inventory against the current prefix, matches all
three selected definitions to their full versions, and compares decoded
inner results with the JSON-RPC record. The two brief sessions have
byte-identical status, edit and retrieval exchanges. The [capture](../benchmarks/cross-language-v1/rattle/local-mcp-refresh.json)
records every exchange including the notification's empty response.

## Scope and reproduction

These are local arm64 Mac observations with development builds, synthetic
Projects and tiktoken 0.12.0. Counts sum the separately tokenized wire
frames. A host may cache schemas, reorganize messages or hide tool output.
Neither tokenizer estimates Claude billing. These measurements do not
establish a performance lead over Rattle or extend production machine-code
proofs. The [earlier 100-caller latency gap](RATTLE-TWENTIETH-REVIEW.md#independent-latency-measurement)
was open at this revision. A [later optimized build](OPT-FOLLOW-THROUGH.md#can-a-100-caller-edit-finish-in-100-ms)
met that target in all 30 warm trials. A shorter reply still requires complete admission.

See [replay commands](../benchmarks/cross-language-v1/rattle/README.md#brief-feedback-and-mcp-discovery).
Sixteen focused workspace tests and 27 Python tests passed. Both offline
token recounts passed. Verification excluded the full gate, hosted jobs,
release compilation, independent host reproduction and model runs.
