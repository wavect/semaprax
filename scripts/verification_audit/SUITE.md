# Which tests actually supported each contract?

The [verification audit](README.md) records completion events for selected
assertions. The suite report uses those fresh observations to tell a reviewer
which clauses depend on a single test, which passing checks happened inside
a failed test, and how many distinct assertions support each clause.

## Example

Save this module as `demo.spx` in a trusted working directory.

```spx
module demo;

@id("demo.next")
fn next(x: i64) -> i64
    requires x >= 0
    ensures result == x + 1
{
    x + 1
}

@id("test.a")
fn first() -> i64
    ensures result == 6
{
    next(2) + next(2)
}

@id("test.b")
fn second() -> i64
    ensures result == 5
{
    next(4)
}

@id("app.main")
fn main() -> i64 { 0 }
```

Set `SPX` to an absolute path to the trusted compiler, `DEMO` to the
absolute path of that directory, and `SCRATCH` to an existing private
directory. Use fresh destinations for the inventory and receipt. Run from
the repository root with Python 3.11 or later.

```sh
tool=scripts/verification_audit/suite.py
printf '%s\n' '["test.a","test.b"]' > "$DEMO/roots.json"
set -- --assertions --compiler "$SPX" --source "$DEMO/demo.spx" \
  --scratch "$SCRATCH" --roots "$DEMO/roots.json"
python3 -I -B "$tool" "$@" --strict > "$DEMO/suite.json"
python3 -I -B "$tool" "$@" --strict --verify "$DEMO/suite.json" --brief
python3 -I -B "$tool" "$@" --strict --min-roots 2 --brief
```

Each of the two contracts on `demo.next` has three passing evaluations.
Only two distinct assertions support each. Under the default policy one
root can account for both clauses. The minimum subset is `["test.a"]`,
breaking the tie by ID. With `--min-roots 2` both roots are required.
Either removal would then violate policy even though neither would leave
a clause entirely uncovered.

Change the second assertion to `ensures result == 8`. Its call still
checks both helper clauses successfully but the assertion fails. Only
`test.a` now supports those clauses. The report retains the failed root's
events and marks the suite incomplete. Replaying the earlier receipt
against this change is refused.

## Interpret the evidence

Supply a JSON list of 1–16 distinct persistent assertion IDs. Each should
identify a pure zero-argument `i64` function with a postcondition in the
audit's supported standalone scalar graph. By default a clean root must return
`i64` zero and pass all its contracts. A nonzero return receives no
credit even when it satisfies every clause. Use `--assertions` only when
the authored contracts define success independently of the return code,
as in the example above. Both reports record `success_policy` and replay
binds the policy. Each full row includes the returned value when available.

The tool runs the ordinary checked interpreter and the separate
[contract trace](../../docs/INTERPRETER-V1.md#optional-contract-trace)
for eligible roots. It validates their agreement on the outcome. Root
order in the report is lexical. The receipt binds the exact input bytes,
so even reordering a JSON list prevents replay of the old receipt.

The `semaprax.contract-suite.v1` report binds the compiler and analysis
tools, source, revision, root inventory and full underlying audit. It has
no proof or execution authority.

- `clauses` is sorted by function ID, phase and clause expression ID.
  Each entry gives `reached` for any recorded event and `supported_by`
  for distinct clean roots with a passing event. A reached clause can
  have zero support. A dropped suffix can hide additional events.
- `rows` preserves the outcome and trace status of each requested root.
  `events` holds zero-based indices into `clauses` with counts of passed,
  failed and aborted checks, omitting zero counts. A clean root must return,
  supply a complete trace without a failed or aborted event and pass all
  its own clauses. Failed, unsupported and truncated roots receive no credit.
- An assertion's own contracts remain in the report under `role=assertion`.
  Provider clauses are all remaining contracts in the module, including
  functions that no assertion reached. Keeping these roles separate lets
  reviewers compare two tests of one provider without demanding both tests
  merely to cover their individual assertions. The supplied inventory
  determines this partition. Verify it against the intended suite.
- `counts.providers` counts provider clauses. `covered` counts those with
  at least one supporter. `below_minimum` includes the uncovered clauses.
  `single_root` counts clauses with one distinct supporter. `lost` lists
  the provider indices that would lose all support if this root were
  removed. `below_after_removal` lists those that would newly fall short.
- `uncontracted` lists inventoried functions without clauses. An incomplete
  inventory leaves the full denominator unknown. `inventory_complete` and
  `decision` must accompany any coverage count.

## Minimum subset and policy

For each provider clause with `s` supporters, retain at least
`min(s, min_roots)`. The search tracks a bit set per support level and
examines at most 65,536 subsets. Among the smallest subsets it returns the
lexically first sorted ID list in `minimum_roots`. An unsupported clause
stays visible even when the minimum subset is empty.

The maximum attained support level and the number of hits divided by
the largest root contribution (rounded up) both bound the minimum from
below. A lexical prefix meeting the target at that bound wins immediately.
Otherwise the search fixes every root whose removal would lose a support
level. It skips a branch if adding all remaining roots would still fall short.

This projection holds the original assertion inventory fixed. Passing a
shorter inventory in a fresh run changes which functions count as
providers. The subset is a review aid. Two assertions can cover the same
clauses but use different arguments or check different behavior. The
calculation establishes neither behavioral redundancy nor permission to
delete tests. Evidence covers concrete interpreter calls only.

| Decision | Meaning |
| --- | --- |
| `covered` | All roots clean, inventory complete, every provider clause meets the threshold |
| `gaps` | At least one provider clause falls below the requested 1–16 roots |
| `incomplete` | Check rejected, inventory incomplete, or a requested root lacks clean evidence |
| `no_provider_clauses` | No provider contracts to measure |

With `--strict`, only `covered` exits 0. Other decisions exit 3. Without
strict mode the command reports all accepted modules with exit 0. Rejected
source exits 3. Invalid options exit 2. Invalid inputs, stale receipts,
output limits and tool refusals exit 1 without a report.

`--brief` emits `semaprax.contract-suite-brief.v1` with counts, decision,
threshold, minimum subset and the digest of the full LF-terminated report.
`--verify` reads an absolute path to the full receipt, regenerates the
analysis and checks exact byte equality before either view is printed.
The source and inventory each have a 1 MiB limit. The underlying audit
and full report each have a 4 MiB limit. The clause inventory is bounded
at 4,096 entries and each trace at 4,096 events. Use stable local inputs
throughout. Content digests cannot rule out replacement followed by
restoration during a read.

## Focused regression

```sh
SPX="$SPX" SEMAPRAX_AUDIT_SCRATCH="$SCRATCH" \
  python3 -I -B -m unittest discover -s scripts/verification_audit -p test_suite.py -v
```
