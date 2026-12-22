# Thera V · Verified repairs, inline hints and documentation

Status: Comparative review.

Audience: compiler and agent tooling contributors.

The [fourth comparison](THERA-FEEDBACK-REVIEW.md) exposed a tradeoff.
SEMAPRAX's shortest diagnostic reply left out the input digest. Preserving
the full JSON envelope made the same repair cycle more expensive than
Thera. This time both new machine-readable routes fit below Thera's text
cost on the paired sample, including the digest.

## Six misspelled calls, six corrections and a recheck

The [live driver](../benchmarks/cross-language-v1/thera/repairs.py)
repeated the previous experiment with the new compiler. It required
the full JSON and brief reports, Thera diagnostics and charges to match
the earlier archive before measuring the two new modes. Each row covers
the complete failed check and corrected check. The first number is for
the original six programs and the second for the edited call arguments.

| Reply mode | Request, o200k | Reply, o200k | Total, o200k | Total, cl100k | Total bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Thera directory check | 588 | 123 | 711 | 709 | 2,105 |
| SEMAPRAX full JSON | 504 | 301 / 304 | 805 / 808 | 800 / 803 | 2,160 |
| SEMAPRAX brief text | 506 | 104 | 610 | 605 | 1,515 |
| SEMAPRAX compact JSON | 506 | 167 / 170 | 673 / 676 | 668 / 671 | 1,626 |
| SEMAPRAX verified edit proposal | 507 | 106 / 109 | 613 / 616 | 608 / 611 | 1,462 |

The [verified edit proposal](EDITOR-SKETCH-V1.md#compact-json-and-proposed-repairs)
saved **95–98 `o200k_base` tokens per cycle (13.4–13.8%)** relative to
Thera and 192 tokens relative to the full SEMAPRAX report. Its price
over the shortest human reply was three to six tokens. The compact
diagnostic option saved 35–38 tokens relative to Thera while preserving
an actionable explanation. Use it when the reason matters or an edit
cannot be established.

For example, the first unknown call `cliz(27,21)` spans bytes 76–87
in the original batch. A diagnostic identifies the whole call. The edit
row `[1,76,80,"clip"]` replaces only the identifier. A client checks
the digest and offsets, then substitutes the suggested spelling. The
driver did this for all twelve calls and recovered the exact good inputs.
A separate regression combines two replacements that change length in
opposite directions with an unaffected middle member.

### What qualifies as a proposal

Thera [attaches a fix to a diagnostic](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/diagnostic.thera#L30-L44)
independently of its severity. The [CLI](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/main.thera#L54-L74)
can apply supported edits to named files. Its [refactoring machinery](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/fix/fix.thera#L1-L37)
also preserves verbatim slices inside a local rewrite. These are useful
design choices for automated changes. Thera's missing-name issue
[#85](https://github.com/thera-lang/thera/issues/85) asks for nearest
spellings. Its [existing checker](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/checker/checker.thera#L4193-L4208)
already teaches qualification in a specific variant case. Our paired
unknown helper calls received the missing names and positions.

SEMAPRAX's plan is intentionally narrower than a general fixer.

1. The ordinary verifier must diagnose an unknown direct call and supply
   exactly one recognized spelling suggestion. The proposed identifier
   must name a helper in the same submitted member. A changed diagnostic
   format can suppress advice. Arbitrary help text is never pasted into
   the program.
2. The compiler remaps through inserted IDs and the generated entry
   point. It changes only the name in a private copy and rechecks the
   entire batch, including successful members. An unresolved second
   error, argument mismatch or ambiguous name suppresses all edits.
3. The response carries the submitted digest. Input drift invalidates
   every row. The original check still exits 1. The client decides
   whether to apply a proposed spelling. Type checking cannot determine
   the intended target.

This addresses the risk of [cascading errors](https://github.com/thera-lang/thera/issues/110)
and the tradeoff between complete and [partial diagnostic reporting](https://github.com/thera-lang/thera/issues/120)
for independent drafts. Neither route streams workspace results.

### Counting rules

The [archived exchanges](../benchmarks/cross-language-v1/thera/repairs.json)
use the same compact inputs and two cached vocabularies as the preceding
study. Each tool is charged for its command and all source bytes on both
attempts, plus complete replies. Each SEMAPRAX command includes LF and
the stdin batch. The Thera command and each source file are separate
messages. The second command is `sketch-check` or `thera check .`.
The edits mode was charged for the second check even though the proposed
batch already passed an internal recheck.

An editor holding existing files could transmit only a patch. An agent
might spend additional tokens finding the right replacement. Neither
effect appears in these numbers. Thera's [productivity study](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/docs/agent-productivity-results.md#L69-L88)
evaluates generated tokens and completed tasks across models. Our
measurements cover text exchanged on twelve scripted cases, with no
model reasoning, schema, onboarding, timing or general productivity claim.

## From cursor help to a checked interval

Thera's [signature help](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/signature_help.thera#L24-L50)
can recover the active parameter from an incomplete call, even when the
cursor is in trailing whitespace. SEMAPRAX's new [hints operation](EDITOR-HINTS-V1.md)
requires a valid complete standalone module. It answers a different
editor question raised in [#122](https://github.com/thera-lang/thera/issues/122).
Which facts in the visible range would otherwise require reconstructing
types, owner identities and parameter order?

The [nested-call fixture](../tests/projections/editor_buffer/hints.rs)
mixes a postcondition, an inferred local and nested calls. Seven hints
including the complete envelope used **1,154 bytes**. The module's
semantic graph used **14,585 bytes**. The 92.1% reduction describes one
projection versus the full graph. The graph contains much more information
and the difference does not measure Thera's LSP response size.

The [variant tooling discussion](https://github.com/thera-lang/thera/issues/192)
highlights a second problem. A case spelling alone cannot establish
which declaration owns it. SEMAPRAX attributes a constructor to its
resolved type ID and case ID. The range operation adds no bare variant
syntax. Its scope excludes incomplete and generic modules.

[Member diagnostics](MEMBER-HINTS.md) also use the actual receiver or
payload. A class method lookup follows the checked ancestor chain and
counts overrides once. Constructor and pattern advice excludes fields
already supplied, even when written later in the input. During testing
we found that ordinary edit distance gives `widht` the same score for
`width` and `weight`. Counting one adjacent swap as one typo identifies
`width`. A tie with a one-letter substitution still suppresses advice.

## Can documentation silently teach a wrong answer?

Thera's [status table](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/docs/documentation.md#L576-L600)
separates implemented doc-comment checks from planned Markdown support.
The pinned CLI rejected `check --docs .` with exit 2. We therefore
tested actual `///` fences using `check --fatal-warnings guide.thera`.
Thera [documents result comments as prose](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/docs/documentation.md#L349-L375).
Its [run-mode proposal](https://github.com/thera-lang/thera/issues/184)
raises determinism and execution concerns. The [broader examples plan](https://github.com/thera-lang/thera/issues/165)
and [extraction issue](https://github.com/thera-lang/thera/issues/126)
motivate explicit coverage of both accepted and rejected examples.

| Claim inside a guide | Thera doc comment | SEMAPRAX Markdown with `--examples --run` |
| --- | --- | --- |
| `6 * 7` returns 42 | Passed | Returned 42, passed |
| `6 * 7` returns 43 | Passed | Returned 42, failed |
| `missing(7)` returns 42 | Failed with `doc-example` warning treated as fatal | Failed with `SPX-T203` before execution |

The input formats differ. Thera accepts embedded expressions. The
[SEMAPRAX guide](DOC-EXAMPLES-V1.md) requires complete modules in a
bounded Markdown profile. A negative fence must produce its declared
diagnostic. A value assertion needs an explicit marker and the caller's
`--run` flag. Otherwise it is reported as deferred and cannot turn the
guide green. A marked program gets a bounded, pure interpreter call.
The tests distinguish a wrong result, a language failure, an effectful
program and fuel exhaustion. No native program or shell command runs
from a guide.

## Evidence and limits

We rechecked [Thera f2e29db](https://github.com/thera-lang/thera/tree/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592)
on 20 December 2026. Its open PRs [224](https://github.com/thera-lang/thera/pull/224)
and [226](https://github.com/thera-lang/thera/pull/226) were dependency
updates. The same local Darwin arm64 runtime and self-compiled frontend
as the [first study](THERA-REVIEW.md) were used, with Rust 1.98 in place
of upstream's 1.100 pin.

The [paired observations](../benchmarks/cross-language-v1/thera/fifth.json)
cover twelve integer cases and eight additional SEMAPRAX checks of
evaluation order, lazy operators and contract failures. The interpreter,
native C and Wasm matched the expected outcomes. The two live archives
reproduced byte for byte. The [replay guide](../benchmarks/cross-language-v1/thera/REPAIRS.md)
includes an offline reconstruction. Production machine-code correctness
remains unproven.

## SEMAPRAX implementation issues

- [#1888](https://github.com/wavect/semaprax/issues/1888) Show inferred local types on unsaved source
- [#1889](https://github.com/wavect/semaprax/issues/1889) Show checked parameter names at argument sites
- [#1890](https://github.com/wavect/semaprax/issues/1890) Connect constructed variants to their explicit case IDs
- [#1891](https://github.com/wavect/semaprax/issues/1891) Select editor hints by byte interval without clipping a response
- [#1892](https://github.com/wavect/semaprax/issues/1892) Suggest method names on the actual receiver
- [#1893](https://github.com/wavect/semaprax/issues/1893) Name near fields in rejected reads and assignments
- [#1894](https://github.com/wavect/semaprax/issues/1894) Suggest only omitted fields of a record or case constructor
- [#1895](https://github.com/wavect/semaprax/issues/1895) Explain misspelled fields in variant match patterns
- [#1896](https://github.com/wavect/semaprax/issues/1896) Check complete SEMAPRAX examples embedded in Markdown
- [#1897](https://github.com/wavect/semaprax/issues/1897) Require negative documentation examples to fail for the specified reason
- [#1898](https://github.com/wavect/semaprax/issues/1898) Check expected values in Markdown with bounded pure interpretation
- [#1899](https://github.com/wavect/semaprax/issues/1899) Bind example reports to the guide and exact example positions
- [#1900](https://github.com/wavect/semaprax/issues/1900) Keep structured draft diagnostics within a compact token budget
- [#1901](https://github.com/wavect/semaprax/issues/1901) Return verified name edits for misspelled helper calls in drafts
- [#1902](https://github.com/wavect/semaprax/issues/1902) Prove all proposed draft edits work together before returning them
- [#1903](https://github.com/wavect/semaprax/issues/1903) Compare source-bound JSON with full Thera failure and recovery cycles
- [#1904](https://github.com/wavect/semaprax/issues/1904) Compare documentation checks on correct and stale expected values
- [#1905](https://github.com/wavect/semaprax/issues/1905) Publish a fifth reproducible Thera comparison with regression evidence
