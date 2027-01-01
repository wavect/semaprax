# AILANG XXXVI — proving a countdown without expanding every call

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

[AILANG's verification command](https://github.com/sunholo-data/ailang/blob/d63b0e52f0a12c4020d444128ce31aa1bbfa726b/cmd/ailang/verify.go#L25-L29)
offers a recursive unfolding depth. Our [previous example](AILANG-THIRTY-FIFTH-REVIEW.md)
used eight active frames. Increasing the limit would handle a longer
countdown but still leave larger inputs unanswered. This pass tests
a separate induction strategy on the same kind of tagged value.

## An entire input domain · #2782

The [new example](../scripts/graph_review/variant-induction.spx) admits
Idle and every Tick from zero to 9,223,372,036,854,775,807. Main calls down
with 64. Direct expansion stops with exit 4. The [induction command](../scripts/graph_review/VERIFY-CONTRACTS.md#induction-over-variant-payloads)
checks all permitted inputs and exits 0. Each recursive step uses a positive
payload, subtracts one safely and preserves the callee's precondition.
The zero and Idle arms return immediately.
The canonical fixture passed the formatter and graph call check. Two
solver runs produced identical 5,053-byte reports. Compact replay
retained the proof digest and verdict in 901 bytes, about 82% smaller.
These are serialized bytes. No model was used to score this change.

## Can one function assume another is correct? · #2783

Only after checking that every selected call within the recursive group
decreases the rank. Every member must establish its guarantees and every
dependency must pass independently. We split the countdown between two
functions that call each other. Both functions and the caller passed.
Changing one decrement to zero blocked all three. An impossible guarantee
did not let the caller claim success.

Every call receives distinct symbolic return slots. A test calls the same
reader at zero and one. Merging their results would make the two guarantees
contradictory and could make a false assertion appear true. Another test
places a negative argument in an unreachable arm, then makes the arm
reachable. These cases exercise both the dependency and branch checks.

## When does a counterexample count? · #2784

A weak guarantee allows either Tick(0) or Idle. The particular implementation
returns Tick(0) for a positive input. A caller that relies on receiving
Tick(0) can fail the inductive proof even though replay succeeds. Its verdict
stays incomplete. Changing the decrement to two produces a real failure.
Tick(1) tries to call down on Tick(−1). The independent interpreter wrapper
confirms the precondition fault. The example's even entry input misses it.

This mode applies to flat Copy variants in pure functions with call-free
contracts. It retains finite solver, expression and replay bounds. The
calculation establishes logical descent, with no promise about available
stack space or execution fuel. It has no authority to alter source,
published manifests or runtime guards.

## Carrying a signed value

The [signed countdown](../scripts/graph_review/variant-signed-countdown.spx)
accepts Idle or a Tick carrying a nonnegative counter and any signed i64.
The example entry starts at (15, −7). The proof covers all admitted
inputs. The counter alone measures progress. Each Tick must finish with
counter zero and the original data. Requiring both fields to be
nonnegative would exclude the example.

On 30 December 2026 the full rank left descent incomplete. With the
[counter selected](../scripts/graph_review/VERIFY-CONTRACTS.md#carry-signed-data-through-a-countdown),
all nine obligations passed and the guarantee permitted exactly one
answer for each input. A modified base case returned zero for the data.
The interpreter confirmed a postcondition failure with code 2.
Z3's default strategy exhausted the resource limit on the original
postcondition. Direct SMT discharged it within the same 100,000 units
and 1,000 ms per query (#3723–#3725).

| Local artifact | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Source | 1,207 | 354 | 354 |
| Full receipt | 5,813 | 2,493 | 2,462 |
| Verified verdict | 372 | 113 | 112 |

Counts include final newlines. Replay requires the full receipt. This
used cached compiler SHA-256
`9e42ffeed496ce8291851722d920187dafa83d1de8011d0edf0440b9831e1084`.
These are local SEMAPRAX measurements. The earlier AILANG reference
remains tied to its cited revision.
