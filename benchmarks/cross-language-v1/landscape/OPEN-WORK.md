# What breaks during a repair?

On 27 December 2026 we looked at [138 open issues and 58 open pull
requests](open-work.json) for ten projects. The sample takes up to 25
recently updated entries of each kind per repository. We also looked for
Rattle PRs about contracts, proof and compiler behavior outside that page.
Counts measure the sample only. An empty result gives no evidence about
implementation quality. The upstream reports below motivate tests. We did
not run peer binaries in this review or assume an open proposal shipped.

## Which promise failed?

A [Rattle user study](https://github.com/anthropics/rattle/issues/1695)
reports 22 gaps in roughly 110 modules, including promises that never
apply to the relevant inputs. Another [pilot](https://github.com/anthropics/rattle/issues/1572)
asks whether contracts derived from an existing body would rule out
historical mistakes. These are specification questions. A
[generated proof rejection](https://github.com/anthropics/rattle/issues/1795)
instead concerns the translation of a program. A proposed
[diagnostic correction](https://github.com/anthropics/rattle/pull/1519)
separates a false judgment from running out of checking steps.
We keep three observations separate in SEMAPRAX.

1. Does a check ever run? The [guard audit](../../../scripts/graph_review/AGAINST.md#can-an-ensures-guard-hide-a-bad-result)
   uses an exact finite partition of the scalar comparison domain. For
   nonnegative inputs, `x >= 0 || result == x` never inspects the result.
   It can be a perfectly valid proof obligation for the wrong requirement.
2. Does the body satisfy a stronger promise? The [compiler control](../../../scripts/graph_review/test_guard_reach.py)
   runs the same call with input 7. A constant-zero body returned 0 under
   the first guard. Changing only the guard to `x < 0` exposed a failing
   postcondition. Returning the input then produced 7. Dead checks,
   impossible inputs and earlier failures have different explanations.
3. Did the executable preserve the checked meaning? Testing a few
   results or proving a restricted backend profile leaves the general
   [translation question](https://github.com/wavect/semaprax/issues/2528)
   open. A reachability witness can describe a result no body generates.

## Which declaration needs repair?

In [AILANG #2991](https://github.com/sunholo-data/ailang/issues/2991)
a long input crossed a limit inside a package. The reporter isolated the
callee by calling functions individually. [PR #2993](https://github.com/sunholo-data/ailang/pull/2993)
discusses identifying it. [Thera #213](https://github.com/thera-lang/thera/issues/213)
shows a different failure where users see the representation of an error
instead of its meaning.

SEMAPRAX records the denied function at the actual entry check. In the
[wrapper regression](../../../tests/interpreter_v1/failure_site.rs), one
branch identified `trace.first` at 3:1 and the other `trace.second` at 5:1.
The second run replaced an unread diagnostic. Reading it twice did not leak
the first site. These coordinates locate the declaration, not the caller.
The machine outcome stays `call_depth_exceeded`. The control exercises the
frame ceiling. It does not force low host stack space or resolve a package
path. A separate [opt-in control](../../../docs/CALL-DEPTH-SITES-V1.md)
compares the same branches in native C and both Core Wasm emitters. The
generated Web and npm packages do not expose the site.

## What should the sender transmit?

[Earlier Kōdo measurements](../../../docs/KODO-FIFTH-REVIEW.md) share
structure between programs. Here we exchange one effectful program at a
time, with a failed repair, interpreter reply, retry, success and full
accepted file. The first message includes instructions and the initial
source together. This changes token boundaries from the [separate-message
study](README.md#repairing-an-effectful-program-3202). The local compiler
was built at `f03b1f382`. Both receipts pin the executable and scripts.

| Arithmetic functions | First raw / text1 | Cold choice | Full raw / text1 | Independent edits | Retained bytes |
|---:|---:|:---|---:|---:|---:|
| 1 | 154 / 353 | raw | 623 / 784 | 598 | 282 |
| 16 | 998 / 1,047 | raw | 3,999 / 3,560 | 2,263 | 2,217 |
| 32 | 1,898 / 1,787 | text1 | 7,599 / 6,520 | 4,075 | 4,313 |

These are o200k_base counts including the full dictionary whenever used.
The [cold selector](cold-handoff.json) sees no future reply. At 16
functions saving 49 tokens initially costs 439 more over the full exchange
if the route stays fixed. cl100k_base chose the same routes and missed 443
tokens there. The small case shows why sending the dictionary by default
is costly.

[Independent retries](independent-retry.json) change what the receiver
accepts. They charge a digest up front and on both attempts. With
cl100k_base the three totals are 600, 2,262 and 4,077. Both candidates use
byte offsets against the retained original. An incorrect submission cannot
move the next edit. The driver prepares the second attempt after observing
the actual contract failure and verifies bytes, exit and streams against
both full-file transports. The [receiver](../../../scripts/check_edits/attempt.py)
neither executes nor publishes the result. The driver runs only its own
fixtures. See [reproduction and exclusions](INDEPENDENT-RETRY.md). The
scripted sender knows the offsets. Neither edit accuracy nor provider cost
was measured.

## Where is time spent, and who can run a tool?

* [Vera PR #2092](https://github.com/aallan/vera/pull/2092) proposes
  deferring library body parsing until the program uses the file.
  A [SEMAPRAX session](../../../docs/VERA-SESSION-REVIEW.md) can retain
  a checked baseline but recomputes candidates. Compare body parses and
  invalidations on identical edits before comparing warm times. A warm
  session cannot explain the cost of the first command.
* [Almide PR #5459](https://github.com/almide/almide/pull/5459) targets
  repeated checks as mutable buffers cross calls. [Issue #5651](https://github.com/almide/almide/issues/5651)
  describes work proportional to text length for a byte count. Both
  motivate counting hidden work even when the arithmetic itself is cheap.
  Comparing copied bytes with wall time would obscure that distinction.
* [AiLangCore #189](https://github.com/AiLangCore/AiLang/issues/189)
  considers runner selection and external tools. Its [adapter proposal](https://github.com/AiLangCore/AiLang/issues/188)
  adds another trust boundary. Our [earlier package and target review](../../../docs/AILANGCORE-REVIEW.md)
  separates package declarations, observed tool readiness and authority
  to execute. The sender here accepts an explicit trusted compiler. The
  text being transmitted cannot select a tool. A digest detects a stale
  base without authorizing the candidate.

## Two controls that change the conclusion

* **A check can run without affecting acceptance.** With
  `((false || result == x) || true) && result >= 0`, the result equality
  runs. The fallback always accepts its containing disjunction. The
  nonnegative check still matters. The [influence mode](../../../scripts/graph_review/AGAINST.md#can-an-ensures-guard-hide-a-bad-result)
  flips one evaluated operand at a time and compares the complete verdict,
  including later clauses. It raises the work charge before enumerating.
* **A stored length can be cheap to read and expensive to access.** In
  [100 native field reads](../almide/PROJECTED-LENGTH.md) the direct
  spelling copied 1,638,400 payload bytes for a 16,384-byte field. The
  rooted view copied zero and returned the same sum. Unrolling 200 view
  expressions first hit a shared-loan limit. That failure has no timing
  or allocation result.

[Follow-up at d6db67f76](../almide/PROJECTED-LENGTH.md#direct-field-read-at-d6db67f76)
removed all 100 direct allocations on both inputs. Passing the same field
to an owning parameter still made 100 copies. The native counter results
measure work in emitted C. They give no Web performance estimate.

## What the wider search changed

The [second sample](open-work-extended.json) adds 351 open issues and 198
open pull requests from a search covering the other 68 GitHub projects in
the [inventory](projects.tsv). Fifty-two of those projects contributed an
entry. These reports prompted five separate checks.

| Question from upstream | What we can check here |
| --- | --- |
| Can a tool apply a repair without interpreting prose? [ilo PR 831](https://github.com/ilo-lang/ilo/pull/831) proposes structured fixes. | [#3213](https://github.com/wavect/semaprax/issues/3213) finds the missing separator before a new-line negation. The primary error points to the bang, but the edit belongs after the preceding call, before any comment. [#3218](https://github.com/wavect/semaprax/issues/3218) tracks the byte edit and candidate check. |
| Does overflow guidance identify the rejected type? [LLMLang issue 57](https://github.com/paulprogrammer/llmlang/issues/57) discusses nonfinite input. | Our lexer rejects nonfinite literals. Its diagnostic at 9e046c278 named f64 even for `1.0e40f32`, whose magnitude fits in f64. [#3222](https://github.com/wavect/semaprax/issues/3222) pairs the narrow refusal with a wide control. |
| How can a caller isolate allocation costs? [AICore issue 575](https://github.com/keaz/aicore/issues/575) asks for attribution. [Bend issue 1266](https://github.com/bendlang/bend/issues/1266) reports nonlinear string matching costs. | [Field reads](../almide/PROJECTED-LENGTH.md) count both clones and new string constructors. At d6db67f76 the direct path avoided both, while 100 consuming calls made 100 constructions. This isolates ownership costs. Matching against increasingly long keywords remains a separate experiment. |
| Would a stale cache change the answer? [Fire PR 197](https://github.com/justrach/firelang/pull/197) discusses comparison coverage across commands. | [Project overlays](../../../docs/PROJECT-OVERLAY-V1.md) can compare source records, revisions, graph bytes and ordered errors with a cold rebuild. An empty cache still shares the compiler's rules. Agreement cannot rule out a bug in those rules. |
| Can evidence follow a different binary? [Calor issue 1703](https://github.com/juanmicrosoft/calor/issues/1703) concerns deployed artifacts. | The [Wasm substitution control](../../../proofs/kernel-stack/codec/README.md) replaces the module and updates the hash. Rejection binds the checked source within this profile. A [receipt seal](../../../docs/JSON-CODEC-PUBLICATION-SEAL-V1.md) still needs runner authority to establish who produced the bytes. |

### How to read the snapshot

On 27 December 2026 each group of four listed repositories shared a page
of up to 20 results per kind, ordered by latest update. The two queries
used `is:open is:issue` and `is:open is:pr`, each scoped with the group's
`repo:` filters. The `extra_issues` and `extra_prs` arrays retain separate
five-result searches for repositories absent from a full page, including
empty responses. One Canlang issue search failed on the old name. Direct
open-item requests for the resolved Canlang and QQ repositories returned
empty lists. Five projects have only external links in the inventory.

Each number resolves under `https://github.com/<repository>/issues/<number>`
or `/pull/<number>` for PRs. Counts are bounded samples. A busy neighbor
can occupy a whole page. Open proposals provide questions to test, and
this snapshot makes no assertion about shipped peer behavior. Run
`python3 -B check_open_work.py` here to check the two inventories, counts,
limits and duplicate identities offline.

## Locations, publication and vacuous proofs

A separate review on 27 December 2026 followed three reports without
changing the counts in the snapshots above.

- [Bend PR 2317](https://github.com/bendlang/bend/pull/2317) follows
  an import error through two callers. SEMAPRAX already carries the
  leaf path. Its parser could advance past the bad attribute before
  choosing the location. In `use function @idx` followed by a newline
  and `(`, the repair belongs on `idx`. If the source ends after
  `@id(` and a newline, the absent argument belongs at EOF.
  [#3393](https://github.com/wavect/semaprax/issues/3393) checks byte
  offsets and display coordinates on both direct and Project paths.
- [AILANG issue 2890](https://github.com/sunholo-data/ailang/issues/2890)
  asks what happens to an earlier stderr write if stdout exceeds a
  limit. The SEMAPRAX [publication policy](../../../docs/HOSTED-COMMAND-BUDGETS-V1.md)
  stages both streams until the decision. A denied command should reveal
  neither. [#3395](https://github.com/wavect/semaprax/issues/3395) places
  a multibyte stderr marker before 2,048 stdout bytes, then independently
  reduces each ceiling by one byte. A fixed compiler diagnostic is allowed.
- [Rattle issue 1664](https://github.com/anthropics/rattle/issues/1664)
  asks whether tightening a bound can make a false guarantee hold because
  it excludes the last input. SEMAPRAX's optional
  [contract review](../../../scripts/graph_review/AGAINST.md) already
  reports an empty domain separately from an admitted input with no
  permitted result. The finite integer-order analysis has a restricted
  grammar. A proof outside it receives no such guarantee.

These checks address local behavior. None measures a competing release
or establishes that a proposal shipped.
