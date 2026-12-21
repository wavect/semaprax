# Explicit checked-body mutation trials

For a parameterized assertion, use the separate
[concrete argument route](MUTATION_ARGS.md).

This opt-in workflow asks whether explicit zero-argument assertion roots
observe caller-supplied candidate implementation changes. It never writes
source, discovers candidates, fabricates edits, or authorizes a gate skip.
The caller provides all absolute paths and controls the trusted compiler:

```sh
python3 -I -B scripts/graph_review/mutation.py \
  --compiler "$SPX" --baseline "$BASELINE" --roots "$ROOTS" --target demo.choose \
  --mutant first="$FIRST" --mutant second="$SECOND" > mutation.json
python3 -I -B scripts/graph_review/mutation.py \
  --compiler "$SPX" --baseline "$BASELINE" --roots "$ROOTS" --target demo.choose \
  --mutant first="$FIRST" --mutant second="$SECOND" --verify "$PWD/mutation.json"
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_mutation.py
```

Roots are a JSON array of unique persistent function IDs (1–16); candidates
are separately provided complete source files with unique lowercase names
(1–16). The target must be an ordinary persistent function distinct from all
roots. Source, inventory and each candidate are capped as in graph review.
Inputs, compiler and analysis module bytes are hashed and rechecked during
execution. Set `TMPDIR` to an SSD directory. The trusted compiler and stable
filesystem remain assumptions: hashes are bindings, not authentication or
locks.

Each source is independently compiled to a checked graph. The baseline must
have eligible roots: zero parameters, at least one postcondition, a pure
persistent scalar call tree, and supported interpreter profile. Each root runs
once against the original source and must return; otherwise the result is
`baseline_inconclusive` and no candidate is run. The same compiler and checked
interface validation as `regression.py` applies to every root and candidate.

A candidate is admitted only if its checked graph contains the same ordinary
function inventory and all non-target checked nodes, non-function metadata,
target fields other than `body`, and test/contract dependency interfaces are
unchanged, while the named target's body differs. This is conservative: a
legitimate candidate may be refused if checked metadata or a call inventory
changes. Candidate compile refusal, no body change, altered assertions,
contracts, declarations or other functions are invalid; they are not kills.
Only checked-graph comparison is used, not textual substring replacement.

All explicit roots run against every admitted candidate, regardless of static
impact selection. The complete matrix distinguishes `detected_contract_failure`
(a root execution observed the compiler's postcondition failure status),
`runtime_failure`, `survived` (all supplied roots returned), and `inconclusive`
(capacity, unsupported profile or no complete observation). A postcondition
failure may originate in a callee, so it is not necessarily a failure of the
root's own clause. With `--trace-failures`, each observed postcondition
failure for an eligible zero-argument `i64` root is independently re-executed
with the compiler's contract trace. The v2 receipt records an attribution only
when the trace is complete and contains exactly one failed ensures clause;
its function and clause identities are checked against the candidate graph,
and its source, revision, root and outcome must match the ordinary execution.
Other scalar root types are marked unsupported. Truncated traces and complete
traces without a unique failed ensures are explicitly unattributed. Malformed,
stale or inconsistent traces refuse the entire report. A trace is a finite
observation, not proof of cause or test adequacy. This option does not change
mutation classifications or exit policy. Repeat `--trace-failures` when
replaying a v2 receipt; replay re-executes the traces. A survivor may be equivalent or unreachable under the selected inputs;
it does not prove a defect or that the tests are adequate. A mutation that
cannot be compiled or checked is never counted as detected.

Exit 0 means every supplied candidate produced an observed contract failure
under these roots; 4 means a survivor, invalid/inconclusive candidate, runtime
failure or baseline problem; 1 means refusal such as drift or stale replay;
2 means CLI syntax error. Neither exit nor receipt proves general coverage,
semantic correctness, or test adequacy. The bounded, deterministic full
receipt binds compiler/tool and source bytes, candidate names, root inventory,
per-root interpreter envelope digests and raw outcome details. `--verify`
recomputes the complete run from live arguments and compares exact receipt
bytes; the receipt never supplies candidate paths, commands or authority.
