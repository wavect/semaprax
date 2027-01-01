# Verify a Web action before starting the server

A function can meet its contract and still be the wrong function to call.
The request tracker’s Finish and Cancel operations both accept a waiting
ticket. Finish promises to display its result. Cancel promises to hide it.
[The action checker](verify_actions.py) checks that the code behind each
name makes the promised change.

## Try it

From the repository root, set `SPX` to the absolute path of a trusted
compiler with Web action postconditions and `TMPDIR` to an absolute
private directory. To find the available IDs, use Python 3.11 or later.
This command works with site packages disabled.

```sh
python3 -ISB scripts/graph_review/verify_actions.py --compiler "$SPX" \
  --scratch "$TMPDIR" --source examples/request-web/tracker.spx --list-actions
```

Look for the function name, inputs, returned fields and ID on each line.

```text
request_action_finish(state, input_ticket) -> {state}  id "requests.finish"
```

IDs use JSON quoting. An action marked `add @id` needs a stable identifier
before verification. Discovery uses the same candidates as `--all-actions`
and includes actions outside the proof subset. It emits no proof or receipt.
If the compiler rejects your file, look for a diagnostic such as
`SPX-P105 at 3:16 — expected type`. The two numbers are the line and
column in your source. The checker shows a bounded first error and
keeps unrecognized compiler output private.

For proof, set `PYTHON` to an isolated Python interpreter with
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

## Check several fields together

[Reserve stock](../../examples/request-web/stock.spx) decreases available
units, adds them to the reserved count and sets the empty flag.
The last guarantee ties the flag to the **new** quantity.

```spx
    ensures result.available == available - input_units
    ensures result.reserved == reserved + input_units
    ensures result.empty == (result.available == 0)
```

Try the original and a copy without the last line. The first command
that runs the checker proves nine obligations and one unique record.
The second exits 3 even though the implementation still behaves correctly.

```sh
DIR=$(mktemp -d "$TMPDIR/stock.XXXXXXXX")
stock=examples/request-web/stock.spx
set -- --compiler "$SPX" --scratch "$DIR" --action stock.reserve --explain
"$PYTHON" -IB scripts/graph_review/verify_actions.py "$@" --source "$stock"
sed '/ensures result.empty/d' "$stock" > "$DIR/weak.spx"
"$PYTHON" -IB scripts/graph_review/verify_actions.py "$@" --source "$DIR/weak.spx"
```

With two units available, zero reserved and one requested, a local
run showed that both `{available=1, reserved=1, empty=true}` and
`{available=1, reserved=1, empty=false}` pass the weaker contract.
Restore the guarantee to rule out the first answer. A different solver
build can choose different inputs.

To try actual failures, change the flag or remove the overflow guard.
Both checks should exit 3. The first points to guarantee 3 with
`available=1, reserved=0, input_units=1`. The second names the
`reserved` initializer. Then exercise the generated JavaScript with
Node using only sites you generated yourself.

```sh
sed 's/empty: available == input_units/empty: false/' "$stock" > "$DIR/bad.spx"
sed '/requires reserved <=/d' "$stock" > "$DIR/unsafe.spx"
"$PYTHON" -IB scripts/graph_review/verify_actions.py "$@" --source "$DIR/bad.spx"
"$PYTHON" -IB scripts/graph_review/verify_actions.py "$@" --source "$DIR/unsafe.spx"
"$SPX" webapp "$stock" -o "$DIR/good"
"$SPX" webapp "$DIR/bad.spx" -o "$DIR/bad"
"$SPX" webapp "$DIR/unsafe.spx" -o "$DIR/unsafe"
node examples/request-web/check-stock.mjs "$DIR/good" "$DIR/bad" "$DIR/unsafe"
```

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
request_action_finish ('requests.finish') — refuted at ensures #1 (4 == 6) with state=5, input_ticket=1
```

State 5 means ticket 1 is waiting. The wrong event returns 4, which is
idle. The first guarantee requires 6, which is visible. Check which event
the action passes to `step`. For direct comparisons the
[explanation](VERIFY-CONTRACTS.md#explain-a-failed-check) shows the
operands from a matching graph replay. The proof checks all input values admitted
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

[Projection](action_projection.py) admits direct `<Entity>Changes`
literals with one to eight stored `i64` or `bool` fields. The Web model
excludes invariants on changes records. The checker matches fields by
identity, checks every initializer in source order and binds all results
together for the guarantees. A field left out of the guarantees can
still fail during initialization. Record updates, protocols and owning
cleanup are outside this subset. The ordinary scalar inventory validates the selected call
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
For [several fields](action_records.py) the solver varies two complete
records at once. This catches alternatives that require changing two
fields together. For large numbers it can try one more query bounding
the inputs and both answers to −2 through 2. Only a successful second
search can replace the original pair. The report lists the field IDs
in declaration order in `fields` and uses named values in both answers.
Single-field reports retain `field` and scalar answers.

The proof concerns the source action. It excludes unselected functions
outside the expanded calls, the correctness of the compiler and solver,
runtime limits, generated code, authorization, row invariants, storage
and the UI. [Browser and server checks](../../examples/request-web/README.md#run-the-full-stack-tracker)
exercise the last steps separately.

## Local measurements

Before the checker displayed comparison operands, a December 30, 2026 focused build of the Web graph emitter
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
SPX_ACTION_COMPILER="$SPX" "$PYTHON" -IB scripts/graph_review/test_action_records.py -v
```
