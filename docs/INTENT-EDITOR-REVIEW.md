# How much editor feedback does an agent need?

Status: Comparative review.

Audience: language server authors and agents that review unsaved source.

21 December 2026 · [Previous study](INTENT-LINT-REVIEW.md) · [Reproduction](../benchmarks/cross-language-v1/intent/EDITOR.md) · [54 framed responses](../benchmarks/cross-language-v1/intent/editor.json)

On a five-function program, Intent sent four warnings for 224 tokens.
SEMAPRAX sent seven located findings for 96 tokens when the client
requested a short list. That difference initially disappeared when we
counted the handshake. A new lint-only profile brings the first exchange
down to 579 tokens against Intent's 678 with o200k, including source,
requests and responses. Editors that need interactive fixes should use
the full profile. Its stronger evidence costs more.

## What the two servers actually did

We rechecked [Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md), still the upstream head.
The [open issue](https://github.com/lhaig/intent/issues/1) concerned a
directory listing. There were no [open pull requests](https://github.com/lhaig/intent/pulls).
The useful comparison came from the [editor design](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0032-lsp-v1-surface.md),
[server](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/server.go#L178-L271) and
[diagnostic tests](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/diagnostics_test.go).

Intent has a practical advantage for active typing. Its
[per-document timer](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/diagnostics.go#L13-L61)
coalesces edits over 150 ms. Its ordinary path checks syntax, types and
style in process. On save it can also run [asynchronous verification](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/verify.go).
Our experiment waited for each update. It did not trigger that separate
save-time verifier or measure latency during bursts.

The servers received matched [Intent](../benchmarks/cross-language-v1/intent/lint.intent)
and [SEMAPRAX](../benchmarks/cross-language-v1/intent/lint.spx) programs
from the fifth study. All source came from the client. We changed a read
of `stuck` to `missing`, restored the original bytes and closed the buffer.

| Event | Intent | SEMAPRAX with checked lint |
| --- | --- | --- |
| Open | Four one-character diagnostic ranges | Seven exact ranges, including the second of two `flag` declarations |
| Introduce a name error | One checker error and five syntax-based lint warnings | One compiler error, advisory review unavailable |
| Restore the program | Four warnings again | Seven warnings bound to the new version |
| Close | Empty publication | Empty publication, previous review discarded |

Intent [continues lint after checker errors](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/diagnostics.go#L81-L126).
That gives immediate stylistic guidance on unfinished code. It can also
suggest that a variable is unused while its intended use is temporarily
misspelled. SEMAPRAX requires successful ordinary checking before publishing
binding-based advice. Its default editor still omits optional lint entirely.

The difference in warning count reflects different rule sets. SEMAPRAX
separates contract-only reads from unused parameters, checks precondition-only
functions and literal true promises, and follows assignments to resolved
bindings. A finding is a reason to inspect the code. No score here establishes
how many true defects an arbitrary program contains.

## The cost of the first useful answer

All values below include frame headers. Each first exchange counts initialization
and all traffic through the first response about the open document, in both
directions. The two sources, capabilities, transport modes and result contents
differ. The archive keeps those differences visible.

| Profile | First response bytes about the file | Response o200k / cl100k | First exchange o200k / cl100k |
| --- | ---: | ---: | ---: |
| Intent push | 829 | 224 / 224 | 678 / 674 |
| SEMAPRAX default push, no lint | 158 | 43 / 45 | 571 / 569 |
| Checked push with edit evidence | 2,647 | 911 / 910 | 1,468 / 1,463 |
| Full diagnostic pull | 2,587 | 900 / 898 | 1,530 / 1,525 |
| Compact diagnostic pull | 1,275 | 326 / 324 | 956 / 951 |
| Short listing with normal editor capabilities | 298 | 96 / 96 | 727 / 724 |
| Short listing with lint-only capabilities | 298 | 96 / 96 | 579 / 578 |

The short listing keeps half-open byte ranges, categories, the document
version and coverage counts. Clients need their original source to read
the names. The lint-only handshake omits navigation, formatting and edit
providers. Keep the larger handshake when those features are needed.
A client that already holds an editor session can request the same listing
without reconnecting.

An unchanged pull used 30 response tokens in both vocabularies. A filtered
request for contract-only inputs took 153 / 151, compared with 445 / 443
for the whole checked inventory. The inventory includes stable IDs,
subjects and ranges. It serves a different purpose from a diagnostic pull.

A short listing followed by full diagnostic recovery costs 996 / 994
response tokens. That is more than paying 900 / 898 for a direct full
pull. On this fixture the short route saves response tokens on average
when fewer than about 89% of listings need a full pull afterward. Counting
the extra 47-token request, a cold lint-only exchange with recovery costs
1,526 / 1,523. Clients needing full evidence every time gain little from
starting with a summary.

## Editing without trusting stale advice

We sent the editor an immutable `_hint` read twice. Echoing the exact
current warning returned three version-bound deletions. The client
reconstructed the new source in memory and sent it as a new document
version. Lint cleared, the adjacent comparison counted one removal, and
replaying the old selection yielded no edit. Changing `_hint` to `_other`
instead kept the count at one. Strict comparison recorded both an addition
and a removal and rejected the regression.

The [host switch](../scripts/editor_lsp/LINT_REVIEW.md) selects the extra
work. New source invokes a separate checked review process after the
ordinary worker succeeds. Identical replacements reuse only validated
lint evidence within the same synchronization chain. The ordinary check
and new version binding still happen. [Pages](../scripts/editor_lsp/LINT_PAGES.md),
short listings and adjacent comparisons read retained results without
a fresh compiler process. Unsupported usage, changed filters, broken
synchronization and missing baselines have explicit responses.

Seven local sessions ran twice. Both captured exactly the same bytes,
including the repeated runs of three older Thera editor studies through
the default server. This evidence covers isolated standalone buffers and
the named replay fixtures. Project lint, save-time solver parity and
production backend correctness are outside this result.

## OPT issues

- [#2140](https://github.com/wavect/semaprax/issues/2140) Check unsaved standalone lint through the trusted compiler
- [#2141](https://github.com/wavect/semaprax/issues/2141) Keep editor lint opt-in and standalone
- [#2142](https://github.com/wavect/semaprax/issues/2142) Validate lint evidence before editor publication
- [#2143](https://github.com/wavect/semaprax/issues/2143) Offer checked LSP edits for discard and unused-binding lint
- [#2144](https://github.com/wavect/semaprax/issues/2144) Integrate checked findings with push and pull diagnostics
- [#2145](https://github.com/wavect/semaprax/issues/2145) Page checked lint over synchronized document snapshots
- [#2146](https://github.com/wavect/semaprax/issues/2146) Give editor warnings precise UTF ranges and actionable explanations
- [#2147](https://github.com/wavect/semaprax/issues/2147) Compare Intent and SEMAPRAX language servers on unsaved programs
- [#2148](https://github.com/wavect/semaprax/issues/2148) Preview coordinated local renames in the editor
- [#2149](https://github.com/wavect/semaprax/issues/2149) Route checked lint actions and bounded review requests
- [#2150](https://github.com/wavect/semaprax/issues/2150) Invalidate lint cursors on change, reopen or filter drift
- [#2151](https://github.com/wavect/semaprax/issues/2151) Expose unavailable or incomplete lint coverage explicitly
- [#2152](https://github.com/wavect/semaprax/issues/2152) Measure full, compact, unchanged and focused editor feedback
- [#2153](https://github.com/wavect/semaprax/issues/2153) Require exact echoed evidence for editor lint actions
- [#2154](https://github.com/wavect/semaprax/issues/2154) Track added and removed findings during live editing
- [#2155](https://github.com/wavect/semaprax/issues/2155) Select editor lint by function and rule
- [#2156](https://github.com/wavect/semaprax/issues/2156) Check live review isolation and invalid input handling
- [#2157](https://github.com/wavect/semaprax/issues/2157) Fit lint pages to explicit response budgets
- [#2158](https://github.com/wavect/semaprax/issues/2158) Demonstrate editor repair and regression review end to end
- [#2159](https://github.com/wavect/semaprax/issues/2159) Test editor review paging against adversarial clients
- [#2160](https://github.com/wavect/semaprax/issues/2160) Validate reconstructed lint edits against candidate bytes
- [#2161](https://github.com/wavect/semaprax/issues/2161) Pin and reproduce the sixth Intent comparison
- [#2162](https://github.com/wavect/semaprax/issues/2162) Regression-test live editor repair refusal and replay
- [#2163](https://github.com/wavect/semaprax/issues/2163) Exercise complete LSP lifecycles with real compiler snapshots
- [#2164](https://github.com/wavect/semaprax/issues/2164) Replay prior editor benchmarks through the new host switches
- [#2165](https://github.com/wavect/semaprax/issues/2165) Offer concise located editor feedback without full diagnostic metadata
- [#2166](https://github.com/wavect/semaprax/issues/2166) Reuse exact lint analyses across identical edits
- [#2167](https://github.com/wavect/semaprax/issues/2167) Verify changed diagnostics without redundant work
- [#2168](https://github.com/wavect/semaprax/issues/2168) Reduce cold-start protocol cost for lint-only clients
