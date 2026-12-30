# Finding a contract failure inside an optional field

[AILANG issue 3074](https://github.com/sunholo-data/ailang/issues/3074)
reports that a property test skipped a record parameter containing
optional text. The [SEMAPRAX example](optional-field.spx) asks the same
question with `D { v: Option<string> }`. It adds a second function to
distinguish checking a contract from accepting a constant answer.
This comparison uses the AILANG issue report. We did not run AILANG.

Both functions promise to return 1. The first always does. The second
returns 0 if the string is present and empty. The earlier local
SEMAPRAX compiler deferred both functions with
`unsupported_parameter_mode`. A focused build of the new sampler
produced these results with seed 7 and a four-case limit.

| Function | Inputs checked | Observed result |
| --- | ---: | --- |
| `always_one` | 4 | Four passed. Other inputs remain unchecked. |
| `empty_is_zero` | 2 | Absence passed. Present empty text failed the first postcondition. |

The bulk report, guided search and individual witness all identify
`d = D { v: Some("") }` and result `0`. The two witness observations
agree, including the zero-based case index 1. Replacing the body of
`main` in a scratch copy with `empty_is_zero(D { v: Some("") })`
reproduced contract status 2 in a separate interpreter run. The same
call with `None` returned 1.

## Reproduce the sample

Set `SPX` to a current SEMAPRAX executable and `SCRATCH` to a private
directory. The example intentionally contains a false postcondition.

```sh
f=benchmarks/cross-language-v1/ailang/optional-field.spx
"$SPX" properties "$f" --seed 7 --max-cases 4
set -- properties "$f" --guided optional_field.empty_is_zero --seed 7 --max-cases 4 --max-probes 8
"$SPX" "$@" > "$SCRATCH/optional.json"
"$SPX" "$@" --verify "$SCRATCH/optional.json" --strict
```

The last command should return 3 for the confirmed counterexample.
Changing the selected ID to `optional_field.always_one` and creating a
fresh receipt should give strict status 4 for incomplete coverage.
The local run exercised the property and witness APIs directly. The
[guided command](../../../docs/PROPERTY-GUIDED-V1.md) uses the same
APIs. See [optional inputs](../../../docs/PROPERTY-TESTS-V1.md#optional-inputs)
for the admission rules.
