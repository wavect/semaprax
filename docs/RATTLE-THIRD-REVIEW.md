# Third Rattle review, 19 December 2026

Status: branch experiment record. Results apply only to the cases described here.

Audience: contributors, tool authors and reviewers.

**A caller needs to know which promise changed, and an editor needs an
exact change it can check.** This pass follows those decisions through the
compiler, filesystem and measurement tools. The [first](RATTLE-OPT-V1.md)
and [second](RATTLE-SECOND-REVIEW.md) reviews cover proof delivery, editor
positions, runtime checks, backends, proof search and release evidence.

[Rattle main][main] remained at the initial release during this pass.
We screened the upstream issue list and read the relevant pinned sources.
The issue reports below are leads. We did not reproduce upstream binaries,
run a matched agent trial, or use community benchmarks as measurements of
SEMAPRAX. Each of the five changes has its own check.

## 1. Which clients can keep calling a changed function?

[Rattle contracts][contracts] use AnTT propositions. A guarantee on return
has a different scope from freedom from panic or termination. A machine can
compare some promises even when it cannot decide the whole release.
[Issue 90][compat] gives a useful case because the type signature stays the
same and the input and output promises move in opposite directions.

For [SEMAPRAX #1032](https://github.com/wavect/semaprax/issues/1032) we
adapted that case to nonnegative i64 inputs. Write A for the old contract
and B for its proposed replacement. A accepts inputs below 100 and returns
at least the input. B accepts inputs below 200 and returns strictly more
than the input. The [live test](../benchmarks/cross-language-v1/contract_review/test_caller_compat.py)
established both forward implications. The reverse review found both kinds
of break. For example, 150 is a valid B input excluded by A. On input 3,
result 3 satisfies A but violates B. These are illustrative values. The
tool retains the kinds of checked counterexamples and withholds model values.

| Obligation for replacing A with B | What the reviewer checks |
| --- | --- |
| Every input accepted by A is accepted by B | Search separately for a false B guard and for a B guard that faults. |
| Every B result on A's domain still satisfies A | Search for a result passing B but rejected by A, including a fault evaluating A. |
| The comparison has meaningful examples | Check both input domains, overlap and at least one common input/result pair. |
| The requested surface is intact | Resolve each explicit ID from both source copies, compare names, modes and types, and report removals. |

The distinction between rejection and a checked fault matters. A guard
containing `x + 1` can overflow at the largest i64. Moving a short-circuit
test ahead of it can remove that failure. A textual diff shows both changes
as edits to the same words. The [nine-function review][sample] classified
six breaks, including two guard faults, and three refinements. A reordered
pair of total guards passed.

A positive result is a statement about the selected pure scalar
specifications. One common example cannot establish a result for every
input. Solver failures, missing support and empty baselines cannot justify
compatibility. Effects, implementations, proof dependencies, module imports,
ABI, progress and scheduling remain separate. Existing caller evidence
still goes through the [proof cache policy](MODULAR-PROOF-TASK-CACHE-V1.md).
Changing a contract is never a substitute for repairing an implementation.

## 2. Can an agent apply formatting without guessing?

AnTT already has [structured check reports and editor data][reports].
The [request for machine diagnostics][machine] highlights a gap between
structured data on one command and a complete machine workflow. The
[AnTT formatter][fmt] can check or print a file. SEMAPRAX's human drift
location previously told the caller where to look but supplied no edit.

[SEMAPRAX #1030](https://github.com/wavect/semaprax/issues/1030) adds
`semaprax fmt app.spx --check --json`. A client holding the source matches
its digest, replaces one UTF-8 byte interval, and checks the resulting
digest. Treat a missing replacement as an explicit refusal to include the
text. Never interpret it as deletion. The [specification][preview] also
covers project ordering, manifest selection and parse errors.

[Six local encoder observations][counts] explain when to use the result.
For one local edit with 128 helpers, the full text cost 4,376 o200k tokens
and the JSON edit cost 157. For one helper the costs were 58 and 145.
For edits spanning both ends of a 16-helper file the costs were 568 and
826. A single interval can carry considerable unchanged text. At 128
helpers that interval exceeded the 4,096-byte limit. Five replies rebuilt
the source exactly and the sixth reported omission. Counting the short
refusal as successful delivery would bias the comparison.

These are reply counts from the branch's Rust encoder in isolation with
canonical text from a prebuilt 0.11.0 compiler. The [measurement procedure][costs]
distinguishes this setup from running the CLI. Keep whole-source access for
small files. For distant edits, a future multi-edit format would need to
justify additional framing, overlap handling and recovery costs on real
edits before displacing this simpler representation.

## 3. What can a formatter accidentally change?

The [upstream writer][replace] creates a sibling, copies file permissions,
then renames it. [Issue 167][metadata] asks about ownership, links and long
names. Reviewing our own writer revealed a separate bug. A failed
exclusive create could reach cleanup even though this process had never
created the existing sibling.

[SEMAPRAX #1029](https://github.com/wavect/semaprax/issues/1029) shortens
the sibling name and enters cleanup only after exclusive creation succeeds.
Unix writes refuse multiply linked targets and special bits. They compare
owner and group before writing data and copy ordinary mode bits.
Preflighting changed project sources detects a later hard link before the
first source is edited. The shared writer also serves selected package
commands, so a previously silent metadata change can now become an error.

Two isolated macOS tests covered a 252-byte filename, owner/group/mode,
hard-link refusal, a preexisting stage and failed rename cleanup. This is
single-file replacement in a trusted working directory. It does not make
a set of source edits atomic, close every filesystem race, or promise ACL
and extended attribute preservation. Use the existing managed workspace
transaction for generation-level consistency.

## 4. Can a diagnostic be rendered and recovered safely?

[Upstream issue 223][terminal] concerns terminal controls reaching human
output. In SEMAPRAX the path field already escaped controls, but a message
could interpolate the same path again. A formatter drift line could also
bypass diagnostic display. [SEMAPRAX #1031](https://github.com/wavect/semaprax/issues/1031)
extends [terminal rendering](HUMAN-DIAGNOSTICS-V1.md#terminal-controls-in-diagnostic-fields)
to these paths, directional marks and control characters. Machine clients
still need the original field values for lookup. Keep human escaping at
the display boundary. Intentionally multiline compiler messages remain
possible. This does not cover every program or third-party logging sink.

## 5. Is a cheaper aggregate hiding a regression?

The upstream [sketch sweep][sweep] compares elaboration and kernel work
for matching outcomes and applies both relative and absolute thresholds.
[Issue 142][edge] identified an inclusive edge. We confirmed the arithmetic
independently in Python. Multiplying 11,000 by 1.1 yielded
12,100.000000000002. Testing 12,100 against that value missed the boundary.

[SEMAPRAX #1033](https://github.com/wavect/semaprax/issues/1033) uses integer
cross-products. It replays the two pinned streams before comparing any
costs. The default thresholds are 10% and 100 tokens or one call. The
absolute token threshold is a local reporting choice. Solver steps, calls
and tokens are different measures.

| Route across 30 edits | o200k sent | o200k received | Total | Calls |
| --- | ---: | ---: | ---: | ---: |
| Fresh summaries | 4,806 | 185,674 | 190,480 | 78 |
| Detailed changes | 4,626 | 105,734 | 110,360 | 52 |
| Compact verdicts | 3,972 | 48,048 | 52,020 | 48 |

The [144 comparisons][costreport] caught six increases in detailed
delivery at full density. Both tokenizers flagged sent, received and
total tokens. Compact delivery crossed no threshold against either
reference. This is a fixed, equally sampled set of five edits at each
of six densities with a held base. Detailed changes carry additional
context. A repair agent may need another request to recover it. Neither
the counts nor the compatibility judgment authorize a release.

## Verification boundary

The [Linux replay at 208d3e286](https://github.com/wavect/semaprax/actions/runs/50535837823)
passed 24 selected Rust tests. The live CLI reproduced the exact source,
canonical text and JSON response hashes for all six formatter observations.
Token counts were computed separately on the Mac. Four caller compatibility
tests used a pinned local compiler binary and installed Z3. Three cost tests
and two edit reconstruction tests covered exact thresholds and invalid
records. Later changes document the results and return the workflow to
manual dispatch. The full gate was excluded. There is no Windows test or
general compiler assurance claim here.

[main]: https://github.com/anthropics/rattle/commit/3237c1496bb7566637d2bacf51c67d8c984d4e56
[contracts]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/GUIDE.md#contracts
[compat]: https://github.com/anthropics/rattle/issues/90
[sample]: ../benchmarks/cross-language-v1/contract_review/caller-compat.json
[reports]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-cli/src/lib.rs#L99-L107
[machine]: https://github.com/anthropics/rattle/issues/64
[fmt]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-cli/src/lib.rs#L93-L97
[preview]: CANONICAL-COMMENTS-V1.md#read-only-edit-preview
[counts]: ../benchmarks/cross-language-v1/repair_context/formatter-cost.json
[costs]: ../benchmarks/cross-language-v1/repair_context/README.md#formatter-edit-costs-1030
[replace]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-cli/src/lib.rs#L610-L629
[metadata]: https://github.com/anthropics/rattle/issues/167
[terminal]: https://github.com/anthropics/rattle/issues/223
[sweep]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/tools/sketch-sweep/sweep.py#L402-L417
[edge]: https://github.com/anthropics/rattle/issues/142
[costreport]: ../benchmarks/cross-language-v1/repair_context/law-cost.json
