# Dynamic schema variants probe

`variants.py` exports ordered `(name, schema bytes, document bytes, valid)` cases and the expected ordered `path=keyword` observations. Six distinct schemas exercise objects, arrays, unions, numeric bounds, local references and schema-valued additional properties. Each schema is compiled once and used for multiple documents in one AILANG process. The final observation checks refusal of an unknown keyword. See the [local comparison](local-comparison.json) for checked observations.

From the repository root, with the pinned artifacts already present and an existing scratch directory on the SSD, run each command separately.

```sh
python3 benchmarks/cross-language-v1/ailang/schema-paired/variants_probe.py --ailang "$AILANG" --module "$MODULE" --scratch "$SCRATCH"
python3 benchmarks/cross-language-v1/ailang/schema-paired/variants_probe.py --ailang "$AILANG" --module "$MODULE" --scratch "$SCRATCH" --strict-bytecode
```

The probe verifies SHA-256 pins, copies the module into a temporary sandboxed driver, and emits JSON including individual observations, mismatches, refusal, stderr and exit status. It exits nonzero on disagreement or probe failure. The temporary directory is removed on exit. Each invocation runs one pass. Elapsed time includes process startup.
