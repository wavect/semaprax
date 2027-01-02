# AILANG application gaps, 1 January 2027

This review compares [AILANG source at 3758df9](https://github.com/sunholo-data/ailang/tree/3758df99eab3f65d2007e5517a52a3962e86d8c4)
and selected open issues and proposals with SEMAPRAX at `f984b012e6`
and the focused changes described below. An open proposal is evidence
of a reported need. Its implementation and release status require separate
checks. The [historical timings](../../../docs/AILANG-REVIEW.md#measurement-scope)
predate the current AILANG execution engine.

## Which gaps matter most?

1. **Check the verifier against execution.** AILANG
   [reports](https://github.com/sunholo-data/ailang/blob/3758df99eab3f65d2007e5517a52a3962e86d8c4/changelogs/v0.32-current.md#L571-L588)
   testing 163 operations on 2,135 inputs. Its comparison exposed disagreements
   on the smallest signed integer and on a negative list offset. SEMAPRAX
   [replays individual counterexamples](../../../scripts/graph_review/FIRST-MATCH-LAW.md#receipts-and-replay).
   The missing measure is how many encoder operations have a concrete
   agreement check. [#4049](https://github.com/wavect/semaprax/issues/4049)
   should make omissions visible whenever an operation is added.
2. **Make one delegated task safe to run locally.** AILANG documents an
   [experimental agent profile](https://github.com/sunholo-data/ailang/blob/3758df99eab3f65d2007e5517a52a3962e86d8c4/docs/docs/guides/agent-tool-policy.md#L9-L28).
   SEMAPRAX has [workspace grants](../../../docs/IMAGE-MCP-ADAPTER-V1.md)
   and [command policy](../../../docs/HOSTED-COMMAND-BUDGETS-V1.md).
   The integration test in [#4083](https://github.com/wavect/semaprax/issues/4083)
   is whether a local agent can propose a repair and test exactly those bytes
   without a shell or the ability to change its own policy.
3. **Prove that an independent consumer can install and run an application.**
   [AILANG package assets](https://github.com/sunholo-data/ailang/blob/3758df99eab3f65d2007e5517a52a3962e86d8c4/std/package.ail#L1-L18)
   include files such as schemas. SEMAPRAX needs an explicit locked asset
   inventory [#4077](https://github.com/wavect/semaprax/issues/4077),
   a publish and install trial [#3825](https://github.com/wavect/semaprax/issues/3825)
   and independent workloads [#3985](https://github.com/wavect/semaprax/issues/3985).
   Measure those workloads on the current compiler during beta.

## What the application trials exposed

| Task | Observation | Follow-up |
| --- | --- | --- |
| Preview a large group | [Scalar expansion](collections/README.md) emits just the requested prefix. AILANG accepts generic groups. | Extend element coverage only with corresponding ownership checks. |
| Aggregate sparse keys | [Measured preflight](collections/README.md) checks capacity before callbacks and increases interpreter work. | Measure the cost of the validation guarantee separately from the map insertion algorithm. |
| Catch an empty successful fallback | [AILANG's client example](https://github.com/sunholo-data/ailang/blob/3758df99eab3f65d2007e5517a52a3962e86d8c4/docs/docs/guides/strict-fallbacks.md#L16-L47) illustrates why the distinction matters. [SPX-LINT024](../../../docs/LINT-V1.md#missing-data-that-becomes-an-empty-success) covers selected checked constructors. | [Joined CLI lint](../../../docs/LINT-V1.md#projects-and-files-with-imports) follows the imported parser. The [editor](../../../tests/projections/language_server/joined.rs) and [SARIF](../../../tests/cli_check_routing_v1/lint_joined.rs) report joined findings. [An owned JSON field](../../../tests/language/printing_web/json_values.rs) can leave through a match or early return. The three engines exercise absent, empty, populated and malformed inputs. |
| Review one edited expression | [AILANG issue 3054](https://github.com/sunholo-data/ailang/issues/3054) and [PR 3061](https://github.com/sunholo-data/ailang/pull/3061) discuss long lines. The SEMAPRAX [indexed update](../../../examples/indexed-updates/src/app.spx#L26) takes 413 characters on one line. | Track review width, changed lines and agent token costs together [#4086](https://github.com/wavect/semaprax/issues/4086). |
| Explain a rejected run | [AILANG PR 3260](https://github.com/sunholo-data/ailang/pull/3260) retains intermediate references for diagnostics. A nested field read in SEMAPRAX exposed an internal expression path. | The field read is covered by [#4084](https://github.com/wavect/semaprax/issues/4084). [Interpreter admission](../../../docs/INTERPRETER-V1.md#explain-a-refused-entry) can now show the path and independent blockers. |
| Distinguish two runs with equal call counts | [AILANG documents function events](https://github.com/sunholo-data/ailang/blob/3758df99eab3f65d2007e5517a52a3962e86d8c4/docs/docs/guides/traces.md#L47-L58). | [Single-file interpreter traces](../../../docs/INTERPRETER-V1.md#call-trace) distinguish call order and omit values. Input-dependent order can still reveal information. |
| Review deep recursion | [AILANG PR 3265](https://github.com/sunholo-data/ailang/pull/3265) proposes static package checks, including advice on non-tail recursion. | [Frame advice](../../../docs/LINT-V1.md#self-calls-that-keep-a-frame) explains where a direct self call keeps its frame, even when a postcondition is the only reason. |

## Follow-up checks

- The [two-refusal application](../../../tests/interpreter_v1/admission_explanation.rs)
  needs two failed interpreter requests if the caller fixes only what each
  first error names. One explanation identifies both edits before the next
  call. This counts diagnostic rounds on a controlled fixture. It does not
  measure model quality.
- A [joined project regression](../../../tests/cli_check_routing_v1/lint_joined.rs)
  checks a contract that fails only when sampled. Concatenating the module
  texts and parsing them as one file dropped the witness. In a separate
  pair, adding a recursive helper with `decreases n` also hid witnesses for
  `checked(0)` and `maybe(0)`. The test requires the same two warnings and
  source ranges in both versions.
- [IEEE checks](../../../scripts/graph_review/OPERATION_COVERAGE.md#floating-point-operations)
  cover 41 operation signatures with 73 closed expressions. Native and Wasm
  each run seven representatives. These counts use a different unit from
  AILANG's historical totals. Tuple and induction coverage remain open.

Two upstream reports suggest additional application trials. In
[AILANG issue 3099](https://github.com/sunholo-data/ailang/issues/3099)
one unreadable directory stopped discovery. Test whether a checked agent
can continue without hiding a denied grant
([#4090](https://github.com/wavect/semaprax/issues/4090)).
[AILANG issue 3111](https://github.com/sunholo-data/ailang/issues/3111)
describes constructors lost across interactive requests. SEMAPRAX already
accepts typed constructors in standalone sessions. Keep imports bound to the
selected application revision when adding project sessions
([#4091](https://github.com/wavect/semaprax/issues/4091)).
