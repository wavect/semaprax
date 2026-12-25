# AILANG XXI | Helper reads, conditional writes and policy widening

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

21 December 2026 · [Previous review](AILANG-TWENTIETH-REVIEW.md) · [Run the experiments](../benchmarks/cross-language-v1/ailang/ifc/README.md) · [Review a policy](../scripts/graph_review/FS-EGRESS.md)

A read can influence a write in three distinct ways. Its value can reach
a write argument, select which argument arrives or determine whether the
write happens at all. The distinction matters when an agent moves the
read into a helper, calls the helper twice or edits the review policy
alongside the code.

The [previous SEMAPRAX branch](https://github.com/wavect/semaprax/blob/cb862edc685216be6f4972343457c2b69007596c/scripts/graph_review/fs_flow.py#L147-L160)
stopped at a read inside a helper. We reproduced the refusal by selecting
`filesystem.run` in the [existing compiler fixture](../scripts/graph_review/test_capability_paths.py).
That root calls a helper which reads and writes. The new review identifies
two dependencies at that call, one on the payload and one on its length.

## What AILANG does today

We checked [v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
and the [development snapshot](https://github.com/sunholo-data/ailang/tree/d700516e5d1a1c5d26156fc66cadff4825f1daa9).
The checker and analysis-limits source files were identical across these
two revisions. The [open triage PR](https://github.com/sunholo-data/ailang/pull/2858)
updates project records. We used the released executable for behavior.

- [The condition rule](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_check.go#L269-L297)
  visits the condition but combines the two branch values for the result.
  The condition label alone need not reach the selected value. That
  explains both the upstream [implicit-flow probe](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/docs/limitation_probes/ifc_implicit_flow.ail)
  and the value-selection control below.
- [Transparent function calls](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_check.go#L568-L589)
  combine the intrinsic result label with actual argument labels. The
  release rejected our constant-returning helper even though its parameter
  was unused. Conservatively retaining the label makes sense for an
  enforcement boundary. Inspecting the checked helper body can also help
  reviewers distinguish an actual use from an ignored argument.
- [The analysis limits](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_analysis_limits.go#L5-L35)
  bound summary size separately from step count. One repeated call can
  produce many distinct dependency paths. SEMAPRAX now also charges
  accumulated path length and encoded finding bytes and refuses oversized
  analyses before issuing a decision.

[Issue #2590](https://github.com/sunholo-data/ailang/issues/2590) asks how
to distinguish read-only authority from permission to write.
[Issue #2591](https://github.com/sunholo-data/ailang/issues/2591) asks
which labelled values may reach standard output operations. These are
independent policy questions. SEMAPRAX already declares `fs.read` and
`fs.write` separately in [Filesystem I/O v1](FILESYSTEM-IO-V1.md).
A function allowed both operations may still carry an unintended
dependency from one to the other.

[Issue #2131](https://github.com/sunholo-data/ailang/issues/2131) and the
[planned egress design](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/design_docs/planned/v1_2_0/m-ifc-phase2-egress-dx.md#L18-L55)
address implicit control, sink policy and label ergonomics. AILANG already
supports compiler-level labels, cross-module summaries and function values.
Its proposed manifest and conditional rules were outside the tested release.

## What the two tools observed

The AILANG driver used `check --json` on a string parameter labelled
`secret` and a user-defined sink forbidding that label. Both the
[explicit control](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/docs/limitation_probes/ifc_explicit_flow_control.ail)
and implicit probe gave the results documented upstream. All four
refusals had the information-flow diagnostic, including the helper's
caller attribution. The [six additional cases](../benchmarks/cross-language-v1/ailang/ifc/measure.py)
are paired by intent with [six checked filesystem graphs](../benchmarks/cross-language-v1/ailang/ifc/egress.py).
SEMAPRAX tracks a chosen file read's length through an opt-in external
review with no exceptions. These are different types and policy boundaries.

| Question | AILANG v1.2.0 | SEMAPRAX review |
| --- | --- | --- |
| Direct use at a sink | Rejected | Data dependency on payload length |
| Use through a forwarding helper | Rejected via helper | Data dependency, two calls to reach the write |
| A helper ignores the selected argument | Rejected | No dependency on that argument |
| An unrelated public value reaches the sink | Accepted | No dependency |
| The condition decides whether or where a sink runs | Accepted | Control over execution, then branch |
| The condition selects the argument | Accepted | Control over payload length |

Three more SEMAPRAX cases test call identity. Two calls to the same read
and write helpers produced two findings. Comparing results of two reads
before selecting a single write length also preserved both origins.
A lazy `||` recorded the false left operand as the condition for running
the write. Sharing a helper's declaration does not merge its invocations.

## A policy change can erase a violation

The [policy experiment](../benchmarks/cross-language-v1/ailang/ifc/local.json)
starts with one allowed payload-length dependency. A second invocation
exceeds that limit. Raising the limit to two clears the excess with no
source change. The new `--deny-widening` flag still catches the relaxation,
even if the exception has no current use. A count measures static witnesses.
It says nothing about runtime frequency.

| Edit | Generation | Replay | Full bytes / tokens | Brief bytes / tokens |
| --- | ---: | ---: | ---: | ---: |
| Add one invocation | 1,607 ms | 1,588 ms | 6,243 / 2,214 | 576 / 202 |
| Raise the exception to two | 899 ms | 896 ms | 7,063 / 2,438 | 574 / 205 |
| Add an unused exception | 899 ms | 897 ms | 3,765 / 1,510 | 556 / 197 |

These are medians over three rotating trials per comparison on one Apple
M3 Pro using a local debug compiler. Identical source bytes share the two
fresh graph compilations. The second process verifies full evidence
before emitting the brief. Counts use `o200k_base` on complete JSON with
LF. The briefs preserved every route and used 87.0% to 91.6% fewer tokens
than their own full reports. This measures review context and local
latency. It does not measure AILANG speed or provider billing.

## Implementation and evidence boundaries

- [#2492](https://github.com/wavect/semaprax/issues/2492) and [#2493](https://github.com/wavect/semaprax/issues/2493) follow helper effects and invocation paths. [Hostile controls](../scripts/graph_review/test_fs_helper_reads.py) include a wrong owner, missing transitive declaration, duplicated call ID and exhausted path work.
- [#2494](https://github.com/wavect/semaprax/issues/2494) and [#2495](https://github.com/wavect/semaprax/issues/2495) distinguish permission limits from live counts and report new or resolved excess. [#2496](https://github.com/wavect/semaprax/issues/2496) and [#2497](https://github.com/wavect/semaprax/issues/2497) bind the full inputs and produce bounded evidence.
- [#2498](https://github.com/wavect/semaprax/issues/2498) and [#2499](https://github.com/wavect/semaprax/issues/2499) pin the release comparison and SEMAPRAX workload. [#2500](https://github.com/wavect/semaprax/issues/2500) prevents reassigning exceptions to a different site on unchanged source.

The review covers one persistent root and its admitted acyclic filesystem
helpers. The caller still pairs labels across different revisions. Static
paths can be infeasible, and failure, timing and host state remain outside
the model. A denial is an external review result. No checked source ran
and no runtime authority changed.
