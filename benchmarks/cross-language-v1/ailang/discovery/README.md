# Live AILANG and SEMAPRAX example discovery

Run in an empty private SSD scratch directory with preinstalled pinned local
`tiktoken` data and explicit trusted binaries:

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/discovery/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/discovery.json"
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/discovery -p test_measure.py
```

There are two distinct experiments. In `shared_queries` both tools receive
the same three literal queries. AILANG returns up to three search hits.
SEMAPRAX reports its total matches and sends complete checked examples
within 8,192 bytes. Result shapes and corpora differ, so a response-size
comparison alone cannot rank them. [Before the guide change](before.json),
`recursion` returned no SEMAPRAX examples. The [updated run](local.json)
returns one checked example. The embedded guide is the only SEMAPRAX corpus.

The second experiment records two deliberately different workflows.
AILANG searches for `recursion`, displays its first pinned example, then
type-checks that source using `ai-check --no-verify --relax-modules`.
The captured stderr includes a module-path warning. SEMAPRAX receives a
known stable identifier, `flow.digit_sum`. This gives it extra information.
The helper checks the example and its canonical formatting. The two
workflows show the cost of each operation separately. They do not measure
an equivalent search task. Both arms include a no-match control.

The receipt counts UTF-8 bytes and pinned o200k/cl100k tokens, with SHA-256
digests, for each actual JSON-serialized argument vector, stdout and stderr.
Local executable and temporary path lengths can change request counts.
Instrumented SEMAPRAX replay records internal compiler calls separately and
requires the replayed page to equal the live response. The example code is
never run by this comparison. The separate installed-guide test executes the
checked local recursion fixture. Counts exclude model prompts and reasoning.
