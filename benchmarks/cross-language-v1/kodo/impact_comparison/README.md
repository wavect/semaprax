# Filtering by name and selecting by dependency

[Local evidence](local.json) changes `increment(x)` from `x + 1` to `x + 2`.
The Kōdo test named `checks arithmetic` expects the old answer. Another
independent test is named `smoke check`. The SEMAPRAX comparison uses
two caller-nominated, persistent zero-argument functions with explicit
postconditions and passes their identities in a separate JSON file.

| Kōdo invocation | Selected | Failed | Process exit |
| --- | ---: | ---: | ---: |
| No filter | 2 | 1 | 0 |
| `--filter increment` | 0 | 0 | 0 |
| `--filter ''` | 2 | 1 | 0 |
| `--filter 'checks arithmetic'` | 1 | 1 | 0 |

The tool verifies the entire runtime transcript for this fixture, including
the failed assertion and observed values. A zero exit by itself cannot tell
these cases apart on the pinned build. Name filtering is useful once the
caller knows which name to select.

The [checked-call comparison](../../../../scripts/graph_review/IMPACT.md)
compiles both revisions and follows call edges back to `demo.check_arithmetic`.
It leaves `demo.smoke` unselected. The script regenerates the full report
and checks a bounded summary against that exact result. A separate invocation
of `run_impacted.py` verifies the live receipt, executes the selected root
and requires a postcondition failure and exit 3. Static selection alone
does not run a test. Neither operation grants permission to skip other tests.

Use the [native replay tools](../NATIVE.md) and a private SSD scratch
directory. Supply absolute paths. Execute these commands separately.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/impact_comparison -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/kodo/impact_comparison/measure.py \
  --compiler "$SPX" --kodoc "$KODOC" --runtime "$RUNTIME" \
  --z3-library "$Z3_LIBRARY" --scratch "$SSD_TMP"
```

The receipt records local artifact identities, source and stream digests,
byte counts, statuses and selections. These identify the observed run.
They cannot authenticate the origin of a supplied tool or prove that
unselected roots are unaffected by other kinds of changes.
