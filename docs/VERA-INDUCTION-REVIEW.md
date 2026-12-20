# Vera IV | Can a recursive repair keep its promise and terminate?

Status: Comparative review.

Audience: verification and contract tooling contributors.

The [previous study](VERA-CALL-REVIEW.md) checked acyclic calls. A
recursive call forces another question. When can a verifier use the
function's own promise to prove its implementation?

**The most revealing case was the two-counter reset.** Both tools ran
the program successfully. The [released Vera verifier](https://github.com/aallan/vera/releases/tag/v0.2.11)
deferred its termination measure to runtime. SEMAPRAX proved a strict
decrease on both recursive edges by comparing a pair of arguments.
An independent experiment also found a concrete interpreter depth limit
on a function with a valid termination proof.

[Use the commands](../scripts/graph_review/INDUCTION.md) ·
[Reproduce the trial](../benchmarks/cross-language-v1/vera/README.md#recursive-trial) ·
[First capture](../benchmarks/cross-language-v1/vera/induction-local.json) ·
[Independent repeat](../benchmarks/cross-language-v1/vera/induction-replay.json) ·
[Backend controls](../benchmarks/cross-language-v1/vera/induction-controls.json)

## Five matched programs

`down` takes a nonnegative argument and promises zero. The entry
function passes 3. The second program changes the base result, the third
changes the subtraction and the fourth passes the same argument back.
The last program resets the second counter every time the first drops.
Both versions use small signed values and have the same intended
contracts. The study does not assume the two languages agree on all
integer or failure semantics.

| Program | Vera verification | SEMAPRAX induction |
| --- | --- | --- |
| [Countdown](../benchmarks/cross-language-v1/vera/recursion/good.vera) | Eight verified obligations | [Proved](../benchmarks/cross-language-v1/vera/recursion/good.spx) for the full admitted signed 64-bit domain, assuming adequate resources |
| [Base returns one](../benchmarks/cross-language-v1/vera/recursion/bad_base.vera) | E500 on the promised result | [Refuted](../benchmarks/cross-language-v1/vera/recursion/bad_base.spx) at zero and reproduced from entry through 3, 2, 1, 0 |
| [Subtract two](../benchmarks/cross-language-v1/vera/recursion/bad_step.vera) | E501 on the recursive call. E522 and E525 leave two checks to runtime | [Refuted](../benchmarks/cross-language-v1/vera/recursion/bad_step.spx) at 1. Replay from entry selected the failing requirement on −1 |
| [Unchanged input](../benchmarks/cross-language-v1/vera/recursion/stuck.vera) | Exit 0 with E525, six verified checks and one runtime check | [Incomplete](../benchmarks/cross-language-v1/vera/recursion/stuck.spx). A positive argument violates strict descent. No stuck-program execution |
| [Reset](../benchmarks/cross-language-v1/vera/recursion/reset.vera) | Exit 0 with E525, ten verified and one runtime check | [Proved](../benchmarks/cross-language-v1/vera/recursion/reset.spx) using the ordered pair `(x, y)` |

The trial requires exact Vera obligation kinds, outcomes, warning codes
and verification counts. A zero exit by itself cannot distinguish the
countdown from the unchanged argument. On the SEMAPRAX side, the exit
codes separate proof, an actual fault, an unresolved proof and refusal.
A solver input that violates one proposed measure does not establish
nontermination. For example, a mutual cycle may still terminate if it
decreases only once per round.

## Where the designs differ

The inspected [development snapshot](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae)
remained 57 commits ahead of the release. The open queue still contained
100 issues and eight PRs. Executions used the pinned release wheel.
Open discussions identify design risks and proposals. Only the captured
runs establish the observed release behavior on these programs.

### Which calls are recursive?

Vera's [decrease check](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L7579-L7631)
identifies expected recursive calls before collecting the expressions
it can translate. Missing a required call prevents a static success.
This is important because skipping the hardest branch can make every
remaining check green. [#1561](https://github.com/aallan/vera/issues/1561)
shows how helper scope, imports and generic specialization complicate
that inventory.

SEMAPRAX computes mutually reachable groups from the checked call graph.
The ordered list of site IDs and targets from lowering must agree with
the graph inventory after sorting both. The checker includes a decision
for every edge, including those blocked by an earlier failure. A group
earns a proof only when the obligations for all reachable members hold.
The current induction profile rejects generic modules. For pure acyclic
generic calls the [earlier command](../scripts/graph_review/CALL_PROOF.md)
can check the concrete instances.

### What decreases and where?

Vera's [parameter indexing](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L16983-L16999)
counts later parameters of the same type. The first integer in `reset`
is `@Int.1` and the second is `@Int.0`. Its release grammar accepts a
list of expressions in `decreases`. The static check above selects
the first one. Vera [rebinds the callee's parameters and checks descent under its path conditions](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L7629-L7698).
On the edge `(x, y) → (x, y − 1)` the first coordinate alone cannot
show a decrease. In this example Vera's default Wasm execution still
returned zero.

SEMAPRAX uses signed integer parameters in declaration order. On the
other edge `(x, 0) → (x − 1, 3)` the first coordinate decreases, so
the reset to 3 is safe. Every compared coordinate has to be nonnegative.
This rule needs no source annotation but can be too restrictive. Vera's
explicit measures can express intent beyond a fixed parameter tuple.
The result here concerns this exact fixture and version.

### Can a repair pass by changing what it promises?

[Vera #1893](https://github.com/aallan/vera/issues/1893),
[the contract-strength discussion](https://github.com/aallan/vera/issues/2062)
and [roadmap PR #2063](https://github.com/aallan/vera/pull/2063)
raise a practical problem for iterative editing. A candidate can be
internally consistent after excluding callers or changing the result.
The [repair command](../scripts/graph_review/check_recursive_repair.py)
binds the existing contract comparison and induction to the same checked
candidate. The [live test](../scripts/graph_review/test_recursive_repair.py)
starts from the trusted countdown.

| Candidate | Baseline comparison | Induction | Combined |
| --- | --- | --- | --- |
| Unchanged | Compatible | Proved | Proved |
| Also require `x <= 10` | Breaking | Proved | Refuted |
| Promise and return one throughout | Breaking | Proved | Refuted |
| Return one only at the base, keep original promise | Compatible | Refuted | Refuted |
| Recur on unchanged argument | Compatible | Incomplete | Incomplete |

The first rejected edit removes inputs above 10. The next replaces a
result that callers rely on. Both pass a standalone proof of their own
contracts. Agents should preserve a trusted baseline and inspect both
decisions. A proposed baseline supplied by the same edit cannot establish
the original intent.

### How much execution evidence is enough?

[Vera #1993](https://github.com/aallan/vera/issues/1993) concerns the
difference between deferring an obligation and establishing runtime
coverage. [#1912](https://github.com/aallan/vera/issues/1912) raises a
separate problem with deeply nested syntax in the checker. That is
different from depth in the running program. [Editor PR #2057](https://github.com/aallan/vera/pull/2057)
also illustrates why long verification work needs its own lifecycle.
Here the local commands bound graph size, solve time, replay depth and
output independently. Source and tool drift invalidate results.
They are opt-in CLI operations with no background editor or build hook.

Two controls show why those distinctions matter.

- In [the mutual failure](../benchmarks/cross-language-v1/vera/recursion/mutual_bad.spx)
  the interpreter calls left, right, left, right before the base fails.
  The actual frame path confirms a fault from main. A local step for
  left cannot independently justify the failed group. The
  [good pair](../benchmarks/cross-language-v1/vera/recursion/mutual.spx)
  proves, while [one unchanged edge](../benchmarks/cross-language-v1/vera/recursion/mutual_stuck.spx)
  blocks the group. In the [disconnected program](../benchmarks/cross-language-v1/vera/recursion/disconnected.spx)
  main proves independently while the module remains refuted.
- The [production controls](../benchmarks/cross-language-v1/vera/induction-controls.json)
  returned zero for countdown and reset and selected a guarantee failure
  for the faulty base across interpreter, native and Wasm. Directly
  interpreting `down(300)` hit `call_depth_exceeded`. The
  [interpreter contract](INTERPRETER-V1.md) limits call depth to 256.
  The reports therefore retain `runtime_limits_proved: false` even
  after successful induction. No larger input was executed on native
  or Wasm to infer a portable capacity guarantee.

## Token costs

Two independent two-pass captures matched byte for byte. The table
sums exact file and response costs for the five matched programs.
All explicit Vera measures and SEMAPRAX identities are counted. The
four extra SEMAPRAX programs, execution output, prompts and schema
instructions are excluded. Both projections recompute the analysis.

| Matched sum | cl100k_base | o200k_base |
| --- | ---: | ---: |
| Vera sources | 556 | 556 |
| SEMAPRAX sources | 445 | 445 |
| Vera verification JSON | 4,552 | 4,564 |
| SEMAPRAX full JSON | 10,485 | 10,686 |
| SEMAPRAX compact JSON | 1,591 | 1,639 |
| Vera source plus verification JSON | 5,108 | 5,120 |
| SEMAPRAX source plus compact JSON | 2,036 | 2,084 |

Compact responses used 65.0% and 64.1% fewer tokens than Vera's
default JSON. With source included, savings were 60.1% and 59.3%.
The full receipts cost more than twice as much as Vera's verification
JSON. They carry exact tool identities, status details and replay hashes.
Vera includes diagnostic prose and repair suggestions. The compact view
requires a reader familiar with the positional schema. No latency or
overall language ranking follows from these counts.

## Work delivered

| Implementation | OPT issues |
| --- | --- |
| [Summary substitution and path conditions](../scripts/graph_review/induction_terms.py) | [#1597](https://github.com/wavect/semaprax/issues/1597) [#1599](https://github.com/wavect/semaprax/issues/1599) [#1600](https://github.com/wavect/semaprax/issues/1600) |
| [Component inventory and induction](../scripts/graph_review/induction.py) | [#1598](https://github.com/wavect/semaprax/issues/1598) [#1601](https://github.com/wavect/semaprax/issues/1601) [#1602](https://github.com/wavect/semaprax/issues/1602) [#1604](https://github.com/wavect/semaprax/issues/1604) [#1606](https://github.com/wavect/semaprax/issues/1606) |
| [Bounded recursive witness replay](../scripts/graph_review/induction_replay.py) | [#1607](https://github.com/wavect/semaprax/issues/1607) [#1608](https://github.com/wavect/semaprax/issues/1608) |
| [Receipt regeneration and compact reports](../scripts/graph_review/prove_induction.py) | [#1603](https://github.com/wavect/semaprax/issues/1603) [#1609](https://github.com/wavect/semaprax/issues/1609) |
| [Production and depth controls](../benchmarks/cross-language-v1/vera/induction_controls.py) | [#1605](https://github.com/wavect/semaprax/issues/1605) [#1611](https://github.com/wavect/semaprax/issues/1611) |
| [Paired study and cost accounting](../benchmarks/cross-language-v1/vera/induction_trial.py) | [#1610](https://github.com/wavect/semaprax/issues/1610) [#1612](https://github.com/wavect/semaprax/issues/1612) [#1613](https://github.com/wavect/semaprax/issues/1613) |
| [Baseline repair decisions](../scripts/graph_review/check_recursive_repair.py) | [#1615](https://github.com/wavect/semaprax/issues/1615) [#1616](https://github.com/wavect/semaprax/issues/1616) |
| Study and [user guide](../scripts/graph_review/INDUCTION.md) | [#1614](https://github.com/wavect/semaprax/issues/1614) |

The focused Python tests cover the symbolic rules, replay capacity,
receipt integrity, live recursive repairs, trial expectations and
production controls. The results are local to the recorded toolchain.
The verifier trusts the checked graph, symbolic encoding and solver.
It supplies no independently checked certificate for production machine
code. The full and changed quality routes were excluded.
