# AILANG JSON Schema import probe

This isolated probe rechecks the pinned macOS arm64 AILANG v1.2.0 release's
`std/json` control and the proposed `std/jsonschema.validate` import. It uses
the shared release runner and sandbox. Each source runs in its own temporary
directory. The pinned binary digest and full revision are checked. The report
contains the sources, raw checker responses, classifications and driver pins.
A missing-module classification requires the exact target module's loading
diagnostic. Other errors are reported separately. A successful import checks
only this call's acceptance. The [local report](local.json) records the
accepted control and missing module.

Use Python with `tiktoken` installed (the shared runner imports it). Set
`AILANG` to the absolute path of the pinned release executable and `SCRATCH`
to an existing private absolute directory on the SSD. Run each command
separately from the repository root.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/schema-import/test_probe.py -v
python3 -I -B benchmarks/cross-language-v1/ailang/schema-import/probe.py --ailang "$AILANG" --scratch "$SCRATCH"
```

The second command emits deterministic compact JSON. It exits zero when the
control passes and the schema import either passes or has the specific missing
module diagnostic. An unrelated checker failure exits nonzero after emitting the
report. Runner errors, timeouts and incorrect binary pins fail without a report.
No network access or source checkout is required.
