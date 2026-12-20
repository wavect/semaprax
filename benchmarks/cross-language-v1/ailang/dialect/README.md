# Foreign dialect diagnostic comparison

This trial pairs valid controls with declaration and conditional mistakes inspired by AILANG [#539](https://github.com/sunholo-data/ailang/issues/539) and [#934](https://github.com/sunholo-data/ailang/issues/934). Both invalid inputs use `function` or `elif`; the controls use each language's admitted spelling. These small examples compare individual responses, not overall language usability.

The driver records the complete JSON replies' SHA-256, byte length, and token counts on the two pinned tokenizers, along with error counts and the first structured suggestion or help (null when absent). It requires a parser error on the intended AILANG line and the expected SEMAPRAX code, source span and contextual help. It checks exits, source stability, tool digests and pinned AILANG version. Runs are sequential with bounded execution time and response size, using temporary files under the supplied scratch directory. The trusted binaries and tokenizer package must be installed locally.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/dialect -p 'test_measure.py'
python3 -I -B benchmarks/cross-language-v1/ailang/dialect/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/dialect.json"
```

The offline mutation tests reject missing or substituted errors and hints. [The local run](local.json) records structured error counts separately
from lines beginning with a parser diagnostic code and location inside an
AILANG message. `text_suggestions` retains the suggestions in that text even
when the structured `first_hint` is null.
