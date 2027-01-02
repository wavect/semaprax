# Compiled schema, shared subset

One schema is compiled once and applied to the 14 documents in
[cases.json](cases.json). [compiled_schema.ail](compiled_schema.ail) has the
same schema and documents for AILANG. The SEMAPRAX side is the library
[compiled.spx](../../../../scripts/json_schema/compiled.spx).

In a local run, AILANG v1.10.0 (819838b, binary SHA-256
`ddc2837c53bb51325b81c0e50191119b86c886bcbf22ca44e13c98ac6721bb10`)
returned the expected line. The existing SEMAPRAX live validator agreed
on all 14 document decisions. From this directory run

```sh
"$AILANG" run --entry main compiled_schema.ail
```

The expected output is `11000000000000 refused refused`: one digit for each
document, then a malformed and an unsupported schema.

The SEMAPRAX test checks the rule and the instance path of each document. It also
checks that the AILANG file holds the same texts in the same order:

```sh
cargo test --locked --test language printing_web::compiled_schema
```

To compare every shared decision with the existing validator, run:

```sh
python3 -B ../../../../scripts/json_schema/compare_compiled.py --compiler "$SPX" --scratch "$TMPDIR"
```

The driver invokes [validate_document.py](../../../../scripts/json_schema/DIAGNOSTICS.md)
for each case and treats an unavailable reference as an error.

Only the decisions are compared across tools. AILANG returns every error, and
SEMAPRAX the first one. This directory holds no captured results or timings.

On macOS arm64, all six focused tests passed across the initial and
corrected runs. The shared test compiled once in the entry and traversed
the same 14 cases twice on the interpreter, native C11 and Node WebAssembly.
The other tests covered canonical text and graph identities, numeric
boundaries, schema refusal, depth, width and the decoded value node limit.
