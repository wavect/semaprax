# Editor symbol response cost

This measurement constructs three deterministic standalone modules with 1, 16
and 128 direct calls to the same explicitly identified helper. A Unicode emoji
in the preceding comment exercises byte offsets after multibyte text. For each
module, the script supplies the exact source on stdin to `editor-buffer
symbols` and `editor-buffer at` for the first and last call, helper declaration,
and the comment. The generated UTF-8 bytes, known declaration and call spans,
identities, target use counts, null comment hit and source digest are checked
against the complete returned projections before any costs are reported.

The receipt includes exact response bytes and token counts on both pinned local
vocabularies, source cost, compiler hash, measurement-script hash and tokenizer
identities. The comparison is one full index versus one lookup for the same
source; every request still supplies the source in full. These response-wire
counts exclude request framing, model prompts, reasoning and latency. They do
not measure compilation or grant authority to edit the source. Results are
local and tied to the supplied compiler.

With Python 3.11+, pinned cached tiktoken vocabularies and a trusted absolute
SEMAPRAX executable:

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/site_cost -p 'test_measure.py'
python3 -I -B benchmarks/cross-language-v1/kodo/site_cost/measure.py --compiler "$SPX"
```
