# AILANG XXXIV — standalone call budgets, variant signatures and SPX answers

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

On 21 December 2026 the AILANG development branch still pointed to
[d63b0e52](https://github.com/sunholo-data/ailang/tree/d63b0e52f0a12c4020d444128ce31aa1bbfa726b).
The [previous review](AILANG-THIRTY-THIRD-REVIEW.md) exposed three
limits in our own results. Compiled runs depended on a metered interpreter
for per-call enforcement, variant verification stopped at scalar function
boundaries and the model bank covered one task. We tested each limit
directly. This review contains no new execution timings for AILANG.

## Can an artifact reject a call on its own?

AILANG's [budget frames](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/internal/effects/budget_frame.go#L97-L133)
check all maxima before recording an operation, including usage in frames
that declare only a minimum. An implementation that meters only the outer
invocation cannot distinguish one helper writing twice from two helpers
writing once each.

Issues #2757, #2758 and #2760 add [compiled per-call frames](HOSTED-COMMAND-BUDGETS-V1.md#compiled-per-call-frames).
Native C checks a linked stack before charging. Wasm compares against
the tightest active ceiling, saving prior ceilings and baseline counts in
call-local storage. The CLI keeps its independent source check and requires
the same boolean result and both transcripts before release.

The [standalone regression](../tests/useful_data/command_frames.rs)
calls a helper twice. Each call appends once. We built and ran each
target directly with empty input and with two input bytes. Neither test
invokes the CLI preflight.

| Rule under test | Observed outcome for both inputs on both targets |
| --- | --- |
| Parent minimum two, each helper minimum one | Success |
| Parent exactly two, each helper exactly one | Success |
| Parent maximum one, child maximum unsigned 64-bit maximum | Denied on second write |
| Helper maximum zero | Denied on first write |
| Helper minimum two | Denied when helper returns |
| Parent minimum three | Denied when parent returns |
| Invocation maximum one, helper exactly one | Denied on second write |

All 28 artifact executions matched expectations. Denials withheld output.
The Wasm test also required budget marker 3 for excess or 7 for shortfall.
A separate test confirmed byte-identical invocation-only output and refusal
of unknown scopes, impossible limits and event capture. Eight CLI tests
passed, including a deliberately disagreeing host.

The compiled command profile covers argument, stdin, stdout and stderr
operations. Framed functions must return scalars. This avoids delegating
ownership of a provisional result when a minimum fails. The profile does
not supply a general OS sandbox or a proof of machine-code correctness.

## Does checking a caller cover every variant?

AILANG's [verification command](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/cmd/ailang/verify.go)
makes contract checks part of a routine development workflow. In SEMAPRAX
the [graph checker](../scripts/graph_review/VERIFY-CONTRACTS.md#variant-parameters-and-results)
now selects a signature-aware engine for acyclic variant calls (#2759).

In the [example](../scripts/graph_review/variant-calls.spx), the entry
point calls `step(make(5))`. That execution never takes the empty case
or the negative guard. Checking each function independently covers both.
For refutations, the verifier reconstructs only the active case and its
payload, checks a fresh wrapper and compares the interpreter's contract
trace. Tests include negative payloads, inactive fields, first-failure
order, guarded arithmetic, unsatisfiable domains and stale receipts.

All three example functions proved. The 4,788-byte receipt replayed
exactly. Its 777-byte summary saved 83.8% of the response bytes. The
full receipt remains necessary for replay. Variant signatures are
monomorphic with flat Copy cases carrying `i64` or `bool`. Recursion
remains on the separate scalar induction route. Runtime guards and the
linear assurance manifest are unchanged.

## How much of the raw failure rate came from formatting?

AILANG's [published baselines](https://github.com/sunholo-data/ailang/tree/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/eval_results/baselines)
motivate a replayable bank with all failures retained. The [four-task
extension](../benchmarks/cross-language-v1/ailang/model-bank/suite/README.md)
adds eight real one-turn generations from two models (#2761, #2762,
#2763). Each task has three public and five hidden input vectors. Both
sets must pass for one success.

| Model | Raw | Adding one LF | Running the compiler formatter |
| --- | ---: | ---: | ---: |
| `claude-haiku-5-5` | 0/4 | 1/4 | 4/4 |
| `claude-sonnet-5-5` | 0/4 | 3/4 | 4/4 |

Every collected response lacked a final newline despite the instruction
to include one. We cannot attribute that to the model or the transport.
The formatter changed non-whitespace tokens in three answers. All four
wrong controls passed the public cases and failed hidden cases after
both transformations. The [result](../benchmarks/cross-language-v1/ailang/model-bank/suite/results.json)
replayed byte for byte. The original task remains a separate experiment.
The combined collection now spans five SPX tasks and ten responses.
It cannot establish held-out performance, a language ranking or the
relative cost of obtaining a correct program.

## Verification scope

Run the linked focused tests, verifier example and offline replay
individually. Memory monitoring stopped two Cargo build attempts on
this host. For these results rustc compiled the changed library sources
and the CLI entry together as a single binary with existing dependencies.
A separate binary compiled the same library sources with the three
standalone test bodies. This avoids producing a new library archive.
The bank pins the CLI executable used for scoring. A standard Cargo
build remains unverified. No full quality gate ran.
