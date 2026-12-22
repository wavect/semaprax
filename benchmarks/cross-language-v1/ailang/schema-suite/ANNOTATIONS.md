# Independent checks of evaluated array items and object properties

[The driver](annotations.py) selects every Draft 2020-12 group in the
[unevaluatedItems](upstream/annotations/validation/tests/unevaluatedItems.json)
and [unevaluatedProperties](upstream/annotations/validation/tests/unevaluatedProperties.json)
files. Both are byte-for-byte copies at the [same revision](https://github.com/json-schema-org/JSON-Schema-Test-Suite/tree/b529d5fbf5e200f4723c3a7f895ca1e8aeb07572/validation/tests)
as the [first suite](README.md) under the [upstream MIT license](upstream/LICENSE).
The driver pins their SHA-256 digests separately from the original sample.

| File | Selected groups | Expected valid | Expected invalid | Total |
| --- | ---: | ---: | ---: | ---: |
| unevaluatedItems | 29 | 42 | 29 | 71 |
| unevaluatedProperties | 46 | 70 | 64 | 134 |
| Total | 75 | 112 | 93 | 205 |

The selection includes tags `2019`, `2020` and `=2020`. It excludes the
19 groups tagged `=2019` and the two tagged `9999`. Unknown tags stop the
run. The number in each group key is the zero-based upstream file index.

The [local capture](local-annotations.json) preserves both profiles'
schema admission results and all v4 interpreter codes. The driver counts
admission by document, so one refused schema affects every instance in its
group. Each interpreter invocation packs up to nine codes into a single
integer. The comparison accepts only code zero as valid and an actual
schema-rule failure as invalid. A parsing failure, input limit, compiler
failure or missing result cannot satisfy a test. Any refusal or mismatch
fails the complete replay.

## Reproduce

Set `SPX` to an absolute SEMAPRAX executable path and `SCRATCH` to an
absolute private directory. Run each step separately from the repository root.
The offline check reconciles the captured codes, bindings to the two pinned
files and all counts. A live run compiles and executes the validators.

```sh
D=benchmarks/cross-language-v1/ailang/schema-suite
python3 -I -B "$D/test_annotations.py"
python3 -I -B "$D/annotations.py" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/run.json"
cmp "$D/local-annotations.json" "$SCRATCH/run.json"
```

[Cross-backend cases](../../../../scripts/json_schema/ANNOTATIONS.md)
check specific diagnostic locations independently. Those cases and this
corpus have different inputs and denominators.

## V5 first-result compatibility

[The indexed diagnostic replay](first_codes.py) generated v5 validators
and compared every first code to the v4 capture. All 205 codes matched.
The [result](local-first-codes.json) pins the baseline and the ordered
per-group codes. A refusal, missing chunk or changed code fails the run.
This comparison covers the first result only. Use the [diagnostic study](../../../../docs/AILANG-TWENTY-SEVENTH-REVIEW.md)
to check later results, offsets and pointers.

```sh
D=benchmarks/cross-language-v1/ailang/schema-suite
python3 -I -B "$D/test_first_codes.py"
python3 -I -B "$D/first_codes.py" --compiler "$SPX" --scratch "$SCRATCH" --verify "$D/local-first-codes.json"
```
