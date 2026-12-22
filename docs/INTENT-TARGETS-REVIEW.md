# Which promises survive compilation?

Status: Comparative review.

Audience: compiler, verification and package tooling contributors.

21 December 2026 · [First review](INTENT-REVIEW.md) · [Reproduction](../benchmarks/cross-language-v1/intent/TARGETS.md) · [Machine-readable results](../benchmarks/cross-language-v1/intent/targets.json)

At `9007199254740992`, the function `step(x) = x + 1` returned its
input on Intent's JavaScript target. Both postconditions passed.
The runner also accepted the next integer, which was outside the
function's legal range. SEMAPRAX's interpreter, native executable and
Core Wasm returned the exact successor and rejected the out-of-range call.

Three distinct questions drove this follow-up to [Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md).

1. Can an incorrect output satisfy every authored clause?
2. Do all targets return the same value or reject the same call?
3. Can an agent identify which dependency choices changed before updating a pin?

## Twelve matched calls on six execution paths

Each function admits exactly one signed integer. For each of four paired
programs, the driver calls the center and both neighbors. That makes 12
calls per execution path and 72 observations per run. `N` below means
`9007199254740992`, or 2 to the power of 53. “Pre” and “post” identify
the phase of the rejected contract. The three SEMAPRAX paths agreed for
every row and are grouped here. The archive retains all three separately.

| Contract and body | Input | Intent Rust | Intent JS | Intent bare Wasm | All three SEMAPRAX paths |
| --- | ---: | ---: | ---: | ---: | ---: |
| Weak, advance | 40001 | Pre | Pre | 40002 | Pre |
| Weak, advance | 40002 | 40003 | 40003 | 40003 | 40003 |
| Weak, advance | 40003 | Pre | Pre | 40004 | Pre |
| Exact, advance | 40001 | Pre | Pre | 40002 | Pre |
| Exact, advance | 40002 | 40003 | 40003 | 40003 | 40003 |
| Exact, advance | 40003 | Pre | Pre | 40004 | Pre |
| Exact, return input | 40001 | Pre | Pre | 40001 | Pre |
| Exact, return input | 40002 | Post | Post | 40002 | Post |
| Exact, return input | 40003 | Pre | Pre | 40003 | Pre |
| Exact, large integer | N − 1 | Pre | Pre | N | Pre |
| Exact, large integer | N | N + 1 | N | N + 1 | N + 1 |
| Exact, large integer | N + 1 | Pre | N | N + 2 | Pre |

Intent's [design](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/DESIGN.md#L194-L204) specifies signed 64-bit
integers. Its [JavaScript emitter](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/jsbe/jsbe.go#L1182-L1183)
writes decimal number literals. The input `N + 1` rounds to `N` as a
JavaScript Number. Computing the expected successor in that same arithmetic
can reproduce the mistake in the contract itself. A separate exact decimal
oracle catches both the wrong value and the missed guard.

The [bare Wasm emitter](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/wasmbe/wasmbe.go#L486-L492)
returned a value for all eight rejected inputs and the bad implementation.
Intent [documents this boundary](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0033-release-flag-strip-policy.md#L49-L56).
The driver invokes the exported function using a BigInt argument. The
Rust and JavaScript programs print their call result. No contract stripping
was requested. This finding applies to the direct bare emitter. Intent's
[WASI command route](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0063-javascript-wasi-bootstrap.md)
uses Rust and a different ABI.

Intent already has [in-language tests](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0029-in-language-testing.md)
and [compares test verdicts](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/compiler/test_runner.go#L705-L733).
Tests can catch disagreements when the assertions expose them. An agent
can also compare exact values across targets without trusting arithmetic
inside each target to calculate the reference answer.

### Run the comparison on another function

The [backend matrix](../scripts/verification_audit/MATRIX.md) starts
from a checked provider and a persistent function ID. It uses guided
domains to select arguments, prioritizes a reduced counterexample and
adds rejected controls outside the range or in excluded holes. Each
wrapper calls the real provider. A changed input invalidates replay.

Keep the decision and the coverage mode together. All three targets
agreed on a postcondition failure for the broken function. That is a
successful reproduction of a bug and a failing strict review. An empty
domain, an unavailable backend or an incomplete sample also cannot earn
strict success. The comparison covers values and phases for tested
calls. It does not prove equivalence of traces, failure locations,
unobserved inputs or arbitrary production machine code.

## Check the contract independently of the function

Intent [proposes replacing the result with an arbitrary value](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0047-contract-integrity.md#L30-L43)
to detect clauses that hold regardless of the body. A related problem
occurs when a clause rejects some wrong values but accepts others. Here
`result >= x` constrains the result and still allows no progress.

The new [result substitution check](PROPERTY-MUTATIONS-V1.md) first runs
the original function. For a passing call it evaluates each alternate
result against the authored clauses, in order, preserving checked failure
semantics. The first failing clause gets credit for rejecting the value.
The check never writes a different implementation.

| Call at 40002 | Intent verified / unverified | Actual output | Result substitutions |
| --- | --- | --- | --- |
| `x + 1` with `result >= x` | 2 / 1 | 40003 | 4 rejected, 3 survived |
| Same body, add `result == x + 1` | 2 / 2 | 40003 | 4 rejected by clause 0, 3 by clause 1 |
| Return `x` with both promises | 2 / 2 | Postcondition failure in checked execution | Baseline failed before substitution |

The first survivor was 40002. A reviewer can now see the gap between
“never decrease” and “advance by one” even though every execution of
the original legal call returned 40003. The [solver translation](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/verify/smt.go#L13-L69)
in this example considers a symbolic result independent of the body.
The counts say how many obligations it discharged. They cannot rank the
two implementations. Similarly, rejecting seven integer alternatives
does not establish uniqueness. An intentionally permissive specification
can legitimately have survivors.

## What an agent spends to inspect the results

The table counts exact response tokens for all four providers, including
the final LF. Selective recovery requests a full report for each nonzero
strict decision after receiving all four compact verdicts. For the matrix
that means the failed implementation. For mutation it also includes the
weak specification.

| Report | Encoding | Four full | Four brief | Brief plus selective recovery |
| --- | --- | ---: | ---: | ---: |
| Backend matrix | `o200k_base` | 5523 | 361 | 1738 |
| Backend matrix | `cl100k_base` | 5391 | 355 | 1697 |
| Result substitutions | `o200k_base` | 1211 | 519 | 1160 |
| Result substitutions | `cl100k_base` | 1184 | 503 | 1127 |

Brief matrix responses saved 93.5% with `o200k_base`. With one full
recovery the saving was 68.5%. Mutation saved 57.1% for summaries and
only 4.2% after both recoveries. For a detailed review of every case,
request full reports once. Recovering all four after asking for briefs
would cost 5884 and 1730 tokens respectively. Recomputing results takes
additional invocations. These counts exclude prompts, source, tool
arguments, computation and latency. They compare two views of identical
SEMAPRAX evidence. Intent's solver summaries answer a different question.

## Separate catalog changes from dependency changes

Intent's [registry workflow](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/cmd/intentc/package_registry_test.go#L78-L235)
is a useful model for testing deployment behavior. We ran that upstream
test using a temporary loopback registry. Installing again kept toolkit
and math_lib at 1.2.0 after newer releases appeared. An explicit upgrade
followed by install selected 1.3.0 and 1.4.0, changing the example result
from 12 to 14. A major upgrade required a separate option. The workflow
also exercised offline installation, vendoring, loss of a cache and a
changed vendored package. The [upgrade command](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/cmd/intentc/main.go#L1828-L1859)
edits a manifest before a separate install refreshes the lock.

For SEMAPRAX, [resolution review](PROJECT-DEPENDENCY-RESOLUTION-V1.md#review-a-candidate-resolution)
replays the old manifest and cache against the stored target pin before
reading the candidate. A stale baseline yields no comparison. The
[focused tests](../tests/project/dependency_resolution_v1.rs) use real
local subjects and check the following decisions.

| Change | Review behavior |
| --- | --- |
| Unused version added | `catalog_only`, strict exit 0, old pin still fails exact verification against the new cache |
| Upgrade or downgrade | Show both selected versions and affected root paths |
| Content replaced under the same version | Show both subject digests |
| Dependency added or removed | Show the available side and changed edges |
| Root range or allowed capabilities changed | Strict exit 3 even when the selected lock remains identical |

The comparison chooses one deterministic shortest path per affected
root. Both snapshots must remain stable during the reads. The command
has no install, network, update or publication authority. Intent's HTTP
registry and SEMAPRAX's local comparison cover different parts of the
workflow. The measurements do not establish registry parity.

## OPT issues

- [#2046](https://github.com/wavect/semaprax/issues/2046) Find wrong scalar results that still satisfy the contract
- [#2047](https://github.com/wavect/semaprax/issues/2047) Authenticate the baseline before reviewing project resolutions
- [#2048](https://github.com/wavect/semaprax/issues/2048) Explain surviving substitutions and decisive clauses
- [#2049](https://github.com/wavect/semaprax/issues/2049) Make mutation budgets and inconclusive outcomes explicit
- [#2050](https://github.com/wavect/semaprax/issues/2050) Replay a compact result-mutation verdict against its original inputs
- [#2051](https://github.com/wavect/semaprax/issues/2051) Test contract sensitivity across weak and exact specifications
- [#2052](https://github.com/wavect/semaprax/issues/2052) Separate package upgrades from catalog noise
- [#2053](https://github.com/wavect/semaprax/issues/2053) Trace changed package selections back to affected roots
- [#2054](https://github.com/wavect/semaprax/issues/2054) Give agents a bounded strict resolution review
- [#2055](https://github.com/wavect/semaprax/issues/2055) Test package review on repeated and stale offline resolutions
- [#2056](https://github.com/wavect/semaprax/issues/2056) Derive matched backend inputs from checked guards
- [#2057](https://github.com/wavect/semaprax/issues/2057) Compare exact scalar returns and contract failures on three SEMAPRAX backends
- [#2058](https://github.com/wavect/semaprax/issues/2058) Distinguish rejected guards and incomplete input coverage in backend comparisons
- [#2059](https://github.com/wavect/semaprax/issues/2059) Replay a compact backend comparison without trusting prior verdicts
- [#2060](https://github.com/wavect/semaprax/issues/2060) Exercise cross-target comparisons on real and hostile fixtures
- [#2061](https://github.com/wavect/semaprax/issues/2061) Measure signed integer fidelity beyond JavaScript’s exact range
- [#2062](https://github.com/wavect/semaprax/issues/2062) Compare guard enforcement and postcondition failures on six execution paths
- [#2063](https://github.com/wavect/semaprax/issues/2063) Test a real weak-contract repair without modifying the implementation
- [#2064](https://github.com/wavect/semaprax/issues/2064) Measure token costs for contract sensitivity and target comparisons
- [#2065](https://github.com/wavect/semaprax/issues/2065) Pin and replay the second Intent comparison
