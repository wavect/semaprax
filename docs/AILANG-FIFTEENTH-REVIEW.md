# AILANG XV — checked cross-file rename and semantic tokens

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

A rename of `score` to `estimate` changed four identifiers across two
buffers. The SEMAPRAX editor returned versioned edits that reconstructed
the expected files exactly. The pinned AILANG release reported method
unavailable for all three probes. The smallest SEMAPRAX edit plan used
more tokens than the tiny source pair. With 32 unrelated declarations,
its output cost fell to 98 or 92 tokens against 679 for the updated source.

[Run the comparison](../benchmarks/cross-language-v1/ailang/refactor/README.md) · [Configure module groups](../scripts/editor_lsp/README.md#explicit-module-groups) · [Plan format](EDITOR-CALL-SITES-V1.md#packed-rename-plans)

**Evidence boundary.** The current Python adapter ran with the previous
direct-call compiler. Its SHA-256 matches [review XIV's executable](../benchmarks/cross-language-v1/ailang/modules/local.json).
Three attempts to compile the new Rust review frame stopped on macOS
memory warnings. The [subsequent build](VERA-REVIEW.md#compiler-follow-up) passed the live callback test. The direct profile remains the editor default.

## Findings from the upstream review

The [development snapshot](https://github.com/sunholo-data/ailang/tree/c7a31ef09a0e2afaf5661e3dd98534db804cd650)
initially had 66 open items including [PR #2828](https://github.com/sunholo-data/ailang/pull/2828)
and [PR #2849](https://github.com/sunholo-data/ailang/pull/2849). The former
examines language and harness behavior together. The latter records CI and
triage work. For a useful comparison we kept the same documents, negotiated
encoding, checked actual protocol results, and saved error costs. We ran
[AILANG v1.1.0](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
on darwin/arm64. The development source informs the design. The executable
determines the measured results.

| AILANG evidence | Consequence for SEMAPRAX |
| --- | --- |
| [Initialization](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/server.go#L104-L136) advertises editor features. [Method stubs](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/unimplemented.go#L118-L176) include rename and semantic tokens. | Distinguish an absent capability, an error, a null answer and an exact executable edit. Check both the advertised capability and the wire result. |
| [Quick fixes](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/code_action.go#L16-L99) derive single-document edits from diagnostics and can load text from disk. | Treat a workspace rename as a different operation. Bind edits to exact client versions and never interpret a document URI as permission to open a file. |
| [References](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/references.go#L35-L110) search open indexes by identifier spelling. [Review XIV](AILANG-FOURTEENTH-REVIEW.md) recorded outdated use ranges after edits. | Derive the target from verified identity. Recheck all resulting texts and compare shifted identities, ownership and positions before returning edits. |
| [Merged PR #2852](https://github.com/sunholo-data/ailang/pull/2852) changed constructor identity, comment attachment and diagnostics. [#2377](https://github.com/sunholo-data/ailang/issues/2377) distinguishes a let-bound imported function from its invocation. | Keep an import alias, a function reference and a local callback variable separate. Use original byte offsets. A rename must leave the callback variable untouched. |
| [#2618](https://github.com/sunholo-data/ailang/issues/2618) describes hard-to-locate type errors. [#2530](https://github.com/sunholo-data/ailang/issues/2530) reports differing setup between compiler entry points. | Preserve compiler codes and mapped locations where available. Always review the original and the candidate with the same profile. A refusal never retries through a weaker profile. |

During verification, the queue grew to 67 items with the opening of
[PR #2853](https://github.com/sunholo-data/ailang/pull/2853). Its
[registry changes](https://github.com/sunholo-data/ailang/blob/9a699ddf240a955eb39d6e152fc0645e071f9913/internal/repl/registry_parity.go)
address differences between the CLI and REPL. Its
[effect tests](https://github.com/sunholo-data/ailang/blob/9a699ddf240a955eb39d6e152fc0645e071f9913/internal/pipeline/effect_alias_and_lambda_poly_test.go)
separate calling an effectful callback from returning a function value.
That distinction matters for hierarchy. An initializer can reference a
provider without calling it. Only a checked invocation belongs in the
caller's outgoing edges. The PR also proposes improvements to alias
diagnostics. These are proposals at this snapshot and did not enter the
release measurement.

## Which names change

The [rename planner](../scripts/editor_lsp/module_rename.py) handles an
explicit ordered group of 2–16 buffers. Consider `lib.score` exported as
`score`, imported as `score` in one consumer and as `compute` in another.

- Selecting the provider or the matching import renames the provider,
  matching imports and their uses. `compute` and its users stay unchanged.
- Selecting `compute` renames that alias and its uses in one document.
  Other declarations named `score` retain their own identities.
- For each original name, the planner records a half-open byte range. It
  constructs the candidate, computes the expected shift at every inventory
  boundary and rechecks the entire group. Any missing, additional or
  redirected edge refuses the change. It also checks the live snapshot
  again before replying.
- Renaming `main`, collisions, stale versions and unsupported targets return
  no proposal. The client must support versioned `documentChanges`. Only
  the client applies edits. The server provides no cross-file commit or
  protection against a client ignoring versions.

After the provider edit alone, the previous alias still resolves through
the persistent ID. The live test checks that intermediate state, then
applies the consumer edit and checks the new definition. Token deltas
are reusable only with a compatible peer snapshot. A peer change forces
a full response. Closing or blocking a member invalidates group navigation.

### Experimental review profile

The [Rust review](../src/editor_sites/modules.rs) adds a separate
`moduleReview` request. Its intended scope includes an immutable local
initialized directly from a function reference. It keys the invocation
by the resolved local binding ID. Arbitrary computed targets and closures
remain outside that scope. The adapter treats references as uses and
includes actual invocations in call hierarchy. It refuses to rename the
local variable as if it were the function.

Review failures can carry up to 16 compiler errors. The mapper translates
canonical ranges only when it can identify the original slot and token
endpoints. Group-wide errors stay unlocated. Adapter tests used synthetic
receipts, including altered identities, spans, peer versions and failed
checks. The later live test also passed with the rebuilt compiler.

## Live comparison

The [capture](../benchmarks/cross-language-v1/ailang/refactor/local.json) and [repeat](../benchmarks/cross-language-v1/ailang/refactor/replay.json)
each run two rotated rounds. We asked for rename preparation, rename and
full semantic tokens at the consumer. We deliberately probed unadvertised
methods to separate capability negotiation from behavior. Each SEMAPRAX
case uses the direct profile. The AILANG baseline has real project files,
and SEMAPRAX receives only open-buffer contents.

| Probe | AILANG v1.1.0 | SEMAPRAX with two functions |
| --- | --- | --- |
| Prepare rename | Unadvertised, −32601 | Correct five-character range at the first call |
| Rename | Unadvertised, −32601 | Two versioned documents and four exact edits |
| Semantic tokens | Unadvertised, −32601 | Four tokens, covering the alias, declaration and two calls |

An unsupported operation is cheap to reject. AILANG spent 1,034 and
1,043 tokens on the exchange, including the three errors. SEMAPRAX spent
1,679 and 1,689 including successful results. The corresponding byte
counts were 3,626 and 5,838. This is a capability comparison. There is
no matched successful AILANG rename latency or token baseline.

SEMAPRAX's median rename times were 4.09 and 4.38 ms across captures,
rising to 15.15 and 15.40 ms with 32 extra functions. The edit list was
identical. The whole group still has to be verified. Two samples per
capture on one host do not support general latency predictions.

## Token economics

The table gives bytes / cl100k_base / o200k_base per LF-terminated payload.
The checked CLI emits the same four edits as LSP. Its standard form binds
each document separately. The packed form uses full SHA-256 over each
ordered group before and after the edit, one width and a list of offsets
per touched document. The results omit command-line options and local
traffic between the adapter and verifier.

| Payload | Two functions | 34 functions |
| --- | ---: | ---: |
| Input | 216 / 71 / 71 | 1,626 / 679 / 679 |
| Updated sources | 228 / 71 / 71 | 1,638 / 679 / 679 |
| Per-document plan | 443 / 217 / 219 | 443 / 215 / 218 |
| Packed plan | 172 / 92 / 91 | 172 / 98 / 92 |

The packed result saves 85.6% and 86.5% of output tokens against full
source replay on the padded case. Charging the original input on both
sides gives 777 versus 1,358 and 771 versus 1,358 tokens, savings of
42.8% and 43.2%. On the tiny case the packed result costs 21 and 20
extra tokens for its bindings and metadata. The tests independently
replay edits, recompute semantic-token positions and reject mutated
receipts. These payload measurements do not measure model success.

## Delivery and verification

| Area | OPT items | Evidence |
| --- | --- | --- |
| Compiler review, error mapping, callback identity | [#1515](https://github.com/wavect/semaprax/issues/1515), [#1516](https://github.com/wavect/semaprax/issues/1516), [#1517](https://github.com/wavect/semaprax/issues/1517) | Subsequent Rust session tests passed |
| Function-value navigation and compiler diagnostics | [#1518](https://github.com/wavect/semaprax/issues/1518), [#1519](https://github.com/wavect/semaprax/issues/1519) | Synthetic and live adapter checks passed |
| Provider and alias rename, negotiation, live replay | [#1520](https://github.com/wavect/semaprax/issues/1520), [#1521](https://github.com/wavect/semaprax/issues/1521), [#1522](https://github.com/wavect/semaprax/issues/1522), [#1523](https://github.com/wavect/semaprax/issues/1523) | Direct-call compiler, both position encodings |
| Token ranges and deltas, folding and selection | [#1524](https://github.com/wavect/semaprax/issues/1524), [#1525](https://github.com/wavect/semaprax/issues/1525), [#1526](https://github.com/wavect/semaprax/issues/1526) | Direct-call live tests and synthetic controls |
| Comparison, costs, replay and compact CLI | [#1527](https://github.com/wavect/semaprax/issues/1527), [#1528](https://github.com/wavect/semaprax/issues/1528), [#1529](https://github.com/wavect/semaprax/issues/1529), [#1530](https://github.com/wavect/semaprax/issues/1530) | Two captures with exact non-timing agreement |
| Source review and publication | [#1531](https://github.com/wavect/semaprax/issues/1531) | This report and the draft PR |

The 107 focused tests comprise 90 editor tests with the prior compiler,
five refactoring controls and 12 previous module comparison controls.
The new live review case was excluded from that count. No full gate or
equivalent sequence ran. The later
[compiler follow-up](VERA-REVIEW.md#compiler-follow-up) ran the focused
Rust filter and live editor case independently of these captures.
