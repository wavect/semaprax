# Standalone verification audit

[Compare lint findings](LINT_DELTA.md) across two revisions to separate
new warnings from retained findings and removed declarations.

Use [boundary pairs](PAIRS.md) to exercise a parameterized provider.
Use [paired boundary review](BOUNDARY-DELTA.md) to check whether a contract
edit fixes an old failure or simply excludes its input.
Use [paired backend review](BACKEND-DELTA.md) to check those same calls
against the interpreter, native executable and Core Wasm on both revisions.
Use [portable suites](PORTABLE.md) to run named scalar tests across
the interpreter, native executable and Core Wasm. For an attribution
question, [suite coverage](SUITE.md) identifies which clean roots
support each observed clause.
Use [operating windows](OPERATIONAL-WINDOW.md) to check recorded operation and
withdraw published claims when their evidence expires.

This opt-in script combines three separate, source-bound observations: the
compiler's `check --json` result and diagnostics, a checked-graph contract
inventory, and optional concrete interpreter executions of explicit assertion
roots. It binds the source, compiler, root inventory, graph and analysis
scripts to digests, and checks inputs again before reporting. It does not
write or modify the source. It uses no shell, limits child output, and creates
private temporary source snapshots only under the caller's scratch directory.
The caller must supply a trusted compiler and stable filesystem; digests are
bindings, not signatures or locks.

**A compiler `verified` footer means the compiler check accepted its input.**
It is not a theorem that its contracts hold. The contract inventory counts functions with preconditions or postconditions,
and reports each category separately; it does not prove those postconditions or their
usefulness. The default case runner executes each supplied zero-argument
assertion once. The optional [contract trace](../../docs/INTERPRETER-V1.md#optional-contract-trace)
runs each eligible root again and identifies the failing function and clause.
A default case failure identifies only the requested root. These finite
observations establish no exhaustive verification, native execution or test
adequacy.
Unsupported, resource-exhausted and failed cases are reported separately.

Use a trusted absolute compiler path, an absolute source, an existing external
SSD scratch directory, and optionally an absolute JSON array of unique stable
root IDs. At most 16 roots are accepted. Roots must be persistent, pure,
zero-argument scalar functions with postconditions, in the supported checked
graph profile. Unsupported graphs and roots are reported as incomplete, never
as passing assertions. No case inventory means `not_requested`; an explicitly
empty inventory cannot pass. `--strict` requires complete graph inventory and
at least one root, all returning successfully. Without `--strict`, an accepted
check may still report incomplete graph coverage; inspect each stage.

```sh
export SPX=/absolute/path/to/semaprax
export SEMAPRAX_AUDIT_SCRATCH='/Volumes/Extreme SSD/path/to/existing/scratch'
root="$PWD/benchmarks/cross-language-v1/kodo/mutation_comparison"
python3 -I -B scripts/verification_audit/check.py \
  --compiler "$SPX" --source "$root/weak-baseline.spx" \
  --roots "$root/weak-roots.json" --scratch "$SEMAPRAX_AUDIT_SCRATCH" \
  --strict > "$SEMAPRAX_AUDIT_SCRATCH/audit.json"
python3 -I -B scripts/verification_audit/check.py \
  --compiler "$SPX" --source "$root/weak-baseline.spx" \
  --roots "$root/weak-roots.json" --scratch "$SEMAPRAX_AUDIT_SCRATCH" \
  --strict --verify "$SEMAPRAX_AUDIT_SCRATCH/audit.json" --brief 2048
SPX="$SPX" SEMAPRAX_AUDIT_SCRATCH="$SEMAPRAX_AUDIT_SCRATCH" \
  python3 -I -B -m unittest discover -s scripts/verification_audit -p 'test_*.py'
```

The full deterministic receipt is the only replay input: `--verify` recomputes
from the live arguments and compares exact bytes before producing output.
`--brief N` returns a prefix of whole case rows and retains every outcome count,
the omitted count, all stage statuses and the full receipt digest; an
insufficient budget is refused. The brief is not accepted as a replay receipt.
No receipt supplies commands, paths or authority.

`--functions` selects the additive v2 receipt with per-function contract
counts and explicit unknown rows for unsupported callable kinds or an
unsupported graph. The compact brief keeps counts and the number of omitted
function rows. These are inventories, not proofs or execution observations.

`--reached` also selects v2 and invokes the separate bounded
`interpret --contract-trace` route for eligible zero-argument `i64` roots.
Each completed clause records its function, phase, expression identity and
passed, failed or aborted outcome. The audit checks those identities against
the checked graph and compares the independently run interpreter outcome.
The trace holds at most 4,096 events and reports any dropped events. In
`--strict --reached`, every inventoried contract clause in the module must
have a passing observation, at least one obligation must exist, all requested
roots must be supported, and no trace may be truncated or contain a failed or
aborted clause. A short-circuited or uncalled clause remains unreached.
This is finite interpreter evidence only; it is neither a proof nor native or
Wasm coverage. A trace that exceeds the response limit is refused.

Exit 0 means the configured audit policy observed no failing requested cases;
3 means the check rejected the source or the policy was not met; 1 means the
run was refused (including tool errors, malformed replies, timeout, drift or
stale replay); 2 means invalid CLI syntax. In particular exit 0 does not
claim proof. All checks are bounded to one MiB of source, 16 MiB graph, 4 MiB
check output and report, and 60 seconds per compiler child. Test only with
focused commands; this tool does not invoke a full quality gate.


The full `--reached` report lists unobserved clause identities. The brief
keeps their count and totals for passed, failed, aborted and dropped events.
Multiple visits to one clause can produce several events. An unobserved
clause might have executed beyond the captured prefix. For separate live
native and Core Wasm observations, see [backend comparison](BACKENDS.md).
