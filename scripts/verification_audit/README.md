# Standalone verification audit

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
usefulness. The optional cases execute each supplied zero-argument assertion
once with the checked interpreter. Passing those cases is not exhaustive
verification, native execution, a proof, or a test-adequacy claim. A reported
postcondition failure may be in a callee; its frame is not identified.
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

Exit 0 means the configured audit policy observed no failing requested cases;
3 means the check rejected the source or the policy was not met; 1 means the
run was refused (including tool errors, malformed replies, timeout, drift or
stale replay); 2 means invalid CLI syntax. In particular exit 0 does not
claim proof. All checks are bounded to one MiB of source, 16 MiB graph, 4 MiB
check output and report, and 60 seconds per compiler child. Test only with
focused commands; this tool does not invoke a full quality gate.
