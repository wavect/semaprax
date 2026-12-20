# Checked long conditions

For a new predicate, supply ordered boolean expressions as a JSON string
array on stdin. Choose a single short-circuit operator and declare each
free scalar parameter. The tool writes one checked expression followed by
LF. It never rewrites an existing file or runs the predicate.

```sh
printf '%s\n' '["enabled || override","n > 0","100 / n > 2"]' |
  python3 -I -B scripts/conditions/compose.py --compiler "$SPX" \
    --operator '&&' --param enabled:bool --param override:bool --param n:i64
```

The result is `(enabled || override) && (n > 0) && (100 / n > 2)`.
Keep the whole expression grouped when inserting it into a larger one.
Always check the final module in its own scope.

The composer accepts 1–1,024 leaves, up to 512 ASCII characters per leaf,
64 KiB of input JSON and 32 named `bool` or `i64` parameters. Its small
alphabet supports scalar conditions and excludes comments, statements,
strings and block syntax. Supply an absolute path to a trusted SEMAPRAX
compiler with [batch checks](../../docs/DIAGNOSTIC-WRITER-V1.md#independent-source-checks-in-one-process).
Invalid input, timeout, a rejected predicate or a mismatched source digest
causes exit 2 with no expression on stdout.

Leaves remain ordered. A compound leaf is wrapped as one operand. The
generator recursively halves lists longer than 32 and groups the right
subtree. Left association supplies the left grouping. Under `&&` the first
false leaf stops evaluation. Under `||` the first true leaf stops it. If
an earlier leaf fails, no later leaf is evaluated. Arbitrarily deep operands
can still exceed the compiler's ordinary syntax limits.

## Evidence

[Local expression costs](local.json) compare 160 identical literals joined
flat with the same literals grouped. Both flat expressions triggered
`SPX-P207`. Both grouped expressions verified and used 330 tokens versus
319 flat for each tokenizer. Counts exclude the test module, the CLI's
final LF, input framing and compiler responses. The interpreter controls
include a division by zero immediately after the midpoint, both reached
and skipped for each operator.

```sh
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/conditions -p test_compose.py
python3 -I -B scripts/conditions/measure.py --compiler "$SPX"
```

Use Python 3.11 or newer for measurement with `tiktoken==0.12.0` and
prepopulated offline vocabularies. Composition only needs the standard
library and the compiler.
