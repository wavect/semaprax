# Finding a contract failure inside an optional field

[AILANG issue 3074](https://github.com/sunholo-data/ailang/issues/3074)
reports that a property test skipped a record parameter containing
optional text. The [SEMAPRAX example](optional-field.spx) asks the same
question with `D { v: Option<string> }`. It adds a second function to
distinguish checking a contract from accepting a constant answer.
The original comparison used the issue report. The later run below
checked the released AILANG binary directly.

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

## Bulk strict checks against AILANG 1.10.0

From this directory, run the [matching AILANG functions](optional_field.ail)
and the two SEMAPRAX functions together with their entry point.

```sh
ailang test --seed 0 optional_field.ail
semaprax properties optional-field.spx --seed 7 --max-cases 4 --strict
```

Both commands should return 1. On macOS arm64, AILANG
[1.10.0](https://github.com/sunholo-data/ailang/releases/tag/v1.10.0)
tested 100 inputs for the constant function and found the empty string
on case 27 for the other. It skipped neither function. The earlier issue
report therefore does not describe this release on this fixture.

SEMAPRAX sampled four inputs for the constant function and found the same
failure on the second input for the other function. The focused compiler
driver reported `empty_is_zero` and `ensures[0]` on standard error.
Both tools found `Some("")`. The two sampling schedules differ, so these
case counts cannot rank the generators. Neither run proves the contract.

## Send a smaller failure report to an agent

From the repository root, append `--brief` to this bulk check.

```sh
semaprax properties benchmarks/cross-language-v1/ailang/optional-field.spx --seed 7 --max-cases 4 --strict --brief
```

With this relative path, the focused bulk CLI driver produced the following
stdout sizes including the final newline. Token counts use tiktoken 0.12.0
and `encode_ordinary`.

| View | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Full | 1,904 | 559 | 545 |
| Brief | 1,055 | 311 | 306 |

Both views returned 1 and printed identical diagnostics. The brief JSON keeps
the failing input `D { v: Some("") }`, result `0`, clause index `0` and
expression `result == 1`. Its source digest matches the full report. Check
`truncation` before using the function list as a coverage inventory.
