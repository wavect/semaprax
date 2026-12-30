# Verify a Web action before starting the server

A function can meet its contract and still be the wrong function to call.
The request tracker’s Finish and Cancel operations both accept a waiting
ticket. Finish promises to display its result. Cancel promises to hide it.
[The action checker](verify_actions.py) checks that the code behind each
name makes the promised change.

## Try it

From the repository root, use an absolute path in `SPX` to a trusted
compiler with Web action postconditions, an absolute private directory in
`TMPDIR` and an isolated Python environment in `PYTHON` with
`z3-solver==5.5.0.0`. The checker installs nothing.

```sh
"$PYTHON" -IB scripts/graph_review/verify_actions.py --compiler "$SPX" \
  --scratch "$TMPDIR" --source examples/request-web/tracker.spx --all-actions --explain
```

Each of Start, Cancel and Finish should report five obligations proved
and a unique result. To focus on one action, replace `--all-actions` with
`--action requests.finish`. Repeat `--action ID` to select several.
Give the action and each helper an explicit persistent `@id`. Automatic
identities can change on an edit.

## Read a failure

Try this in a fresh private directory. The checker should exit 3.

```sh
DIR=$(mktemp -d "$TMPDIR/actions.XXXXXXXX")
sed 's/step(state, 2, input_ticket)/step(state, 1, input_ticket)/' \
  examples/request-web/tracker.spx > "$DIR/incorrect.spx"
set -- --compiler "$SPX" --scratch "$DIR" --source "$DIR/incorrect.spx" --all-actions
"$PYTHON" -IB scripts/graph_review/verify_actions.py "$@" --explain
```

A local run printed this line for Finish.

```text
request_action_finish ('requests.finish') — refuted at ensures #1 (execution failure) with state=5, input_ticket=1
```

State 5 means ticket 1 is waiting. The wrong event returns 4, which is
idle. The first guarantee requires 6, which is visible. Check which event
the action passes to `step`. The proof checks all input values admitted
by the preconditions, including values that a particular deployment may
never store.

The full report keeps the solver inputs. A separate concrete graph
evaluator must reproduce a refutation. It may also try up to 64 smaller
tuples of booleans and small integers. It keeps an extra example only
when the same root obligation, actual failing clause, call stack, sites
and status recur. There is no claim of global minimality. With the
arguments above, the first two commands below should exit 3. The last
one exercises both recorded examples when a smaller one was found.
Run it only on a trusted, freshly generated local site.

```sh
"$PYTHON" -IB scripts/graph_review/verify_actions.py "$@" > "$DIR/bad.json"
"$PYTHON" -IB scripts/graph_review/verify_actions.py "$@" --verify "$DIR/bad.json" --verdict
"$SPX" webapp "$DIR/incorrect.spx" -o "$DIR/bad-site"
node examples/request-web/check-action-witness.mjs "$DIR/bad.json" "$DIR/bad-site"
```

## Handle the result in a tool

| Exit | Result | What to check |
| --- | --- | --- |
| 0 | `proved` | Every selected action meets its guarantees and has exactly one permitted result for each admitted input. |
| 2 | Refusal | Inspect the action shape, compiler version, identities, prior receipt and byte budget. There is no stdout. Run `semaprax webapp FILE --graph` for source diagnostics. |
| 3 | `refuted` | Inspect the failing obligation and its replayed arguments. |
| 3 | `ambiguous` | Two distinct answers pass the same contract. Check for a missing guarantee. |
| 4 | `incomplete` | Look for a missing guarantee, empty domain, unsupported expression or solver limit. |

Omit the display flags for a full JSON report. Repeating the invocation
with `--verify FILE` recomputes it and demands byte equality before any
output. `--verdict --max-bytes 512` requests a short JSON summary with
the digest of that full report. `--explain` is for interactive use.
The byte limit applies to the selected response, including its newline.
A changed compiler or checker requires new evidence even if it emits the
same result. Reports grant no permission to edit, serve or deploy.

## Proof boundary

The checker asks the named compiler for `webapp snapshot.spx --graph`
in private scratch space. It binds the original source, Web graph,
revision, compiler, checker and solver. The trusted compiler verifies
the module and binds its application model before returning the graph.
The current input is a capability-free Web library with v10 nodes.
`--all-actions` selects record-returning functions with `_action_` in
their names before applying proof restrictions. Unsupported candidates
refuse the whole selection. Scalar computed fields are outside it.

[Projection](action_projection.py) admits direct single-field
`<Entity>Changes` literals. The field must match a stored `i64` or
`bool`. The Web model excludes invariants on changes records. The
initializer is the sole value to evaluate. The checker substitutes its
scalar result only for the corresponding result-field projections.
No other fields, record updates, protocols or owning cleanup are
admitted. The ordinary scalar inventory validates the selected call
closure. Each action and helper is pure, with at most four scalar
parameters. Calls expand with their own preconditions, bodies and
guarantees. A helper's specification is never assumed in place of its
implementation. Recursive calls and unsupported shapes cannot establish
success. Only the selected roots receive a proof over their entire
declared domains.

[The solver](call_proof.py) checks safety of ordered guards, a nonempty
domain, body safety and every guarantee. If a body query is unknown, it
may retry the same query with direct SMT and then check up to 32 outer
conjuncts separately under the identical premises. Each has the same
per-query limits. Nested guards remain intact. Every part must pass.
[Uniqueness](scalar_unique.py) asks whether two different answers could
pass the same guarantees with the same input. It independently evaluates
both proposed answers before reporting ambiguity.

The proof concerns the source action. It excludes unselected functions
outside the expanded calls, the correctness of the compiler and solver,
runtime limits, generated code, authorization, row invariants, storage
and the UI. [Browser and server checks](../../examples/request-web/README.md#run-the-full-stack-tracker)
exercise the last steps separately.

## Local measurements

On December 30, 2026 a focused build of the Web graph emitter
(`2eb949ead325`) checked 15 obligations and three unique results. A private
copy wired Finish to Cancel. Both the solver input and the smaller example
failed the same postcondition in the generated action. The table counts
complete UTF-8 output with tiktoken 0.12.0, including the final newline.
The short responses replayed the full report. Digest-dependent counts
will vary with tool builds.

| Output | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Full success report | 6,136 | 2,354 | 2,310 |
| Successful JSON verdict | 244 | 84 | 81 |
| Success with `--explain` | 259 | 51 | 51 |
| Miswired actions with `--explain` | 289 | 62 | 62 |

For the [focused regressions](test_verify_actions.py), use the same
environment and run this command.

```sh
SPX_ACTION_COMPILER="$SPX" "$PYTHON" -IB scripts/graph_review/test_verify_actions.py -v
```
