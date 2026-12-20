# Shared signed inputs for identity properties

This opt-in experiment replays one **fixed ordered list** of signed i64 inputs
against the existing `valid` and `broken` Kōdo and SEMAPRAX identity fixtures.
The independent expected value is the input itself. The broken fixture is also
expected to return one less for inputs above 100. Negative, zero, threshold,
above-threshold and i64 maximum cases are included. No random generator is
involved; the independent-generator results remain in `local.json` unchanged.

```sh
python3 -I -B benchmarks/cross-language-v1/kodo/property_comparison/shared_inputs.py \
  --compiler "$SPX" --kodoc "$KODOC" --runtime "$RUNTIME" \
  --z3-library "$Z3_LIBRARY" --scratch "$SSD_TMP" > "$SSD_TMP/shared-inputs.json"
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/property_comparison -p test_shared_inputs.py
```

All binaries/libraries and the existing scratch directory must be absolute.
Each Kōdo fixture is preserved through its identity function, replacing only
the exact recognized generated-property test with one named assertion per
fixed input. `kodoc test` compiles and runs the entire ordered batch once per
fixture. The tool validates every named test, summary count, actual failure
operands, exit and both streams; Kōdo's zero exit on failed tests is not a pass.

SEMAPRAX runs its existing source and postcondition unchanged. Its checked
interpreter terminates each call on a failed postcondition, so the tool invokes
it once per input rather than inferring later results or removing the contract.
Each envelope is checked and bound to the exact source, graph revision,
function, input and compiler. A successful return must equal the independent
oracle; a failing case must carry the exact `semaprax.contract.v1` code 2. A
failed SEMAPRAX call does not expose a return value, and the report leaves it
null rather than borrowing Kōdo's value.

The report binds the exact ordered input list, original fixtures, derived Kōdo
source, checked graphs, binaries and helper code, with per-case observations.
An empty Kōdo test selection and a missing SEMAPRAX function are explicitly
checked and recorded as controls, never counted as passes. Processes run
serially under private scratch. This is finite test evidence only: it does not
establish generator equivalence, broad cross-language equivalence, backend
performance, or correctness on unsampled inputs. No source fixture is changed.

In the [local replay](local-shared.json) each language passed all 11 correct
cases. Each detected the four defects at 101, 102, 1,000 and the i64 maximum
and passed the remaining seven broken-fixture cases. The report's common
`postcondition_failed` category pairs a Kōdo test assertion with a SEMAPRAX
postcondition refusal. Only Kōdo exposed the incorrect value. The failure
markers and the independent empty-selection controls are part of the receipt.
