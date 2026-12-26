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

## Real VS Code provider wire

The focused extension-host script `editors/vscode/test/extension-host/provider-cost.js`
runs the actual standalone Go to Definition provider on the same 1/16/128-call
fixtures. It captures the actual `at` response used by the provider and a
fresh complete `symbols` response from the same compiler, checks the selected
editor range and binds source, compiler, host script and extension code hashes.
Set `SPX`, `SEMAPRAX_EDITOR_BUFFER_TMP` and the absolute SSD path
`SEMAPRAX_PROVIDER_COST_OUTPUT` when launching that host script.

After the host succeeds, validate its exact captured wires and count the two
pinned tokenizers without another compiler run:

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/site_cost -p 'test_provider_measure.py'
python3 -I -B benchmarks/cross-language-v1/kodo/site_cost/provider_measure.py \
  --compiler "$SPX" --host-report "$SEMAPRAX_PROVIDER_COST_OUTPUT"
```

This records compiler-to-extension response bytes, not model input, latency or
provider billing. The host report is local evidence from the selected extension
and must be kept separate from externally authenticated or hosted results.

The [local VS Code 1.140.0 replay](local-provider.json) measured 326 bytes
for the selected site versus 9,065 for the full listing at 128 calls. That
is 108 vs 2,594 `o200k_base` tokens and 108 vs 2,593 `cl100k_base` tokens.
The editor still sent the complete 3,500-byte source. The receipt includes
the smaller fixtures too.

## Four positions in one unsaved buffer (#3134)

When the caller needs several sites, send the source once to
`editor-buffer at-batch`. For one call, the full inventory was cheaper.
For 16 and 128 calls, selecting the four positions together cost less than
either the inventory or repeated lookups. The [receipt](batch.json) uses the
compiler at `87ec4ab7a` with tiktoken 0.12.0. It counts the command including
its final LF, the complete stdin and the unmodified reply as separate frames.

| Calls | Four at requests | One symbols | One at-batch |
| ---: | ---: | ---: | ---: |
| 1 | 636 | 186 | 258 |
| 16 | 1,164 | 588 | 390 |
| 128 | 5,191 | 3,798 | 1,399 |
| Total o200k_base | 6,991 | 4,572 | 2,047 |
| Total cl100k_base | 7,001 | 4,570 | 2,042 |
| Total bytes | 20,368 | 15,091 | 6,085 |

The first three rows use o200k_base. Queries cover the first and last
call, a declaration and a comment. With one call, first and last coincide.
The [driver](batch.py) runs each distinct command once per fixture (17 actual
launches) and checks the answers including duplicates and misses. Charging
the repeated single lookup only once lowers its total to 6,817 o200k_base
and 6,827 cl100k_base across 11 launches. Batching uses three launches.
These are CLI exchanges. The extension-host measurement above has a
different boundary and covers only one selection per buffer.

```sh
python3 -I -B benchmarks/cross-language-v1/kodo/site_cost/batch.py --compiler "$SPX"
```
