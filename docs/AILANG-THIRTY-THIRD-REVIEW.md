# AILANG XXXIII — grants, contract checks and model answers

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

On 21 December 2026 we revisited three observations from the December 20
comparison against [AILANG at d63b0e52](https://github.com/sunholo-data/ailang/tree/d63b0e52f0a12c4020d444128ce31aa1bbfa726b).
The [previous review](AILANG-THIRTY-SECOND-REVIEW.md) covered filesystem
policy and editor coordinates. This review checks what a CLI user can
enforce, what a verifier can establish and what happened when two models
wrote SPX. The peer observations below come from source inspection. The
execution results here are SEMAPRAX measurements.

## What happens before output leaves a command?

AILANG's [run flags](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/cmd/ailang/main_run.go#L53-L55)
include explicit or inferred capabilities and a supervised operator policy.
Its [budget stack](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/internal/effects/budget_frame.go#L97-L133)
counts a minimum-only frame on every matching charge. Checking maxima
alone misses this case. A parent can also exhaust its allowance while
each individual helper invocation stays within its own limit.

SEMAPRAX already had Rust meters. Issues #2749, #2750, #2753, #2754
and #2756 put them behind [a CLI policy](HOSTED-COMMAND-BUDGETS-V1.md#run-a-command-under-policy).
An operator grants a subset of argument reads, stdin reads and writes to
stdout and stderr. Declared effects never grant authority. A count limit
can reject an empty write. A byte ceiling can reject a single large write
after operation counts have passed. Both failures discard both transcripts.

| Selected route | Invocation and publication | Nonempty per-function policy |
| --- | --- | --- |
| Interpreter | Hosted meters | Fresh frames on every call, with enclosing limits still active |
| Native line command | Generated C compiled locally | Metered interpretation before compilation, then exact result and two-stream comparison |
| Core Wasm line command | Generated module with bundled Node adapter | Same preflight and comparison before releasing output |

The [eight CLI tests](../tests/useful_data/command_policy_cli.rs) exercise
minimums, nested and repeated calls, strict input admission, denied grants,
binary boundaries, false returns and legacy behavior. A substitute Wasm
host returned a different transcript in a well-formed envelope. The CLI
withheld the result. The interpreter can return a redacted JSON receipt.

These controls apply to explicit policy runs. The compiled check compares
observations on one input and cannot count calls inside a standalone
artifact. The compiler and local runners must be trusted. The policy
does not provide AILANG's general network allowlist, filesystem sandbox
or wall-clock supervisor. This command profile admits no network or
filesystem operations.

## What does a successful contract check establish?

AILANG exposes [Z3 verification and bounded recursion](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/cmd/ailang/verify.go#L25-L29)
and tests [integer division and remainder](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/internal/smt/int_divmod_test.go).
Comparing only the [linear manifest backend](SMT-DISCHARGE-V1.md)
overlooks SEMAPRAX's existing checked-graph call expansion, induction
and signed arithmetic tools.

Issues #2747 and #2748 added [one verification command](../scripts/graph_review/VERIFY-CONTRACTS.md)
and extended it to local Copy variants with scalar payloads. The checker
selects expansion or induction from the call graph. It evaluates selected
constructor fields in order, even when ignored, and tries guards only
after their patterns match. An unproved descent obligation blocks a
recursive proof. Signed division and remainder check zero and overflow
on executed paths.

The [example](../scripts/graph_review/variant-contract.spx) proved its
identity contract and caller. The full receipt measured 4,116 bytes.
The 549-byte summary saved 86.7% of the bytes and requires the full
receipt for replay. Ten focused tests and eighteen existing graph tests
passed. Unsupported types, solver limits and actual counterexamples
remain distinguishable. Function interfaces remain scalar. Generic or
recursive variants and owned payloads lie outside this translation.
Runtime guards stay in place. These graph results neither populate the
assurance manifest nor certify emitted machine code.

## How often did model answers run unchanged?

AILANG publishes [versioned evaluation baselines](https://github.com/sunholo-data/ailang/tree/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/eval_results/baselines).
Issues #2751, #2752 and #2755 banked two real answers on the same
882-byte [public SPX validation prompt](../benchmarks/cross-language-v1/ailang/model-bank/prompt.txt).
Both generations used one turn with tools disabled. The prompt omitted
test vectors. The scorer ran the public and hidden projects separately.

| Model | Input / output tokens | Raw public and hidden | After formatting a copy |
| --- | ---: | --- | --- |
| `claude-haiku-5-5` | 956 / 531 | Both rejected with `SPX-G170` | Both passed |
| `claude-sonnet-5-5` | 935 / 131 | Both rejected with `SPX-G170` | Both passed |

The [bank and offline replay](../benchmarks/cross-language-v1/ailang/model-bank/README.md)
preserve **0/2 raw** and **2/2 after formatting**. The scorer verified
canonical repeat formatting. A deliberately wrong precedence rule passed
the public tests but still failed the hidden tests after formatting.
Five scorer tests passed and the full result replayed byte for byte.

These results cover one validation task on one host. The hidden overlay
is public in Git. Training exposure is unknown. The two samples provide
no language ranking or estimate of held-out success.

## Reproduction boundary

Follow the linked CLI fixture, proof example and offline scoring instructions
separately. For this run a memory monitor stopped a single-job Cargo rebuild.
The CLI and focused Rust harnesses were compiled directly with rustc using
the existing library and dependencies in this checkout's private build
directory. The help catalog regression also passed. The score pins the
tested executable. A fresh build may produce a different digest. No full
quality gate ran.
