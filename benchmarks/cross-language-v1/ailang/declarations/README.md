# Declaration diagnostics comparison

This local trial pairs accepted and deliberately invalid programs for a wrong
second argument, excess call arity, and an integer literal in a Boolean record
field. The examples follow the diagnostic concerns in AILANG
[#2618](https://github.com/sunholo-data/ailang/issues/2618) and
[#2302](https://github.com/sunholo-data/ailang/issues/2302); they are matched
intent, not identical language syntax or proof of general diagnostic quality.

The harness runs AILANG `check --json`, SEMAPRAX `check --json`, and SEMAPRAX
`editor-buffer check` and `explain 0 65536`. It checks exits, source stability,
and the complete diagnostic sequence. SEMAPRAX diagnostics must preserve code,
severity, message and byte span from the ordinary check; the explain page must
reproduce those rows with independently computed UTF-16 positions and source
excerpts. Error spans must overlap the intentionally invalid expression. AILANG
errors are recorded as returned; an absent structured location is not inferred
from its message. Parser failures cannot stand in for the intended type errors.
For each invalid SEMAPRAX fixture, the enriched context must match the exact
source-derived declaration, call, argument or initializer spans and persistent
identities. The receipt records the context kind, diagnostic location and number
of fields; unrelated rows must omit context. Raw output hashes, byte lengths and pinned `o200k_base` and
`cl100k_base` token counts identify the actual responses. The source and tool
hashes are local bindings, not provenance or behavioral equivalence evidence.

All processes are sequential, with bounded output and private files under the
explicit scratch directory. The trusted AILANG binary must identify the pinned
v1.1.0 release. Obtain its tokenizer data from the pinned local installation;
this harness does not install dependencies or invoke a full quality gate.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/declarations -p 'test_measure.py'
python3 -I -B benchmarks/cross-language-v1/ailang/declarations/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/declarations.json"
```

The four offline tests mutate diagnostics, spans, source context and exits.
The [local receipt](local.json) contains all six observations. The invalid
cases triggered `SPX-T205`, `SPX-T204` and `SPX-T215` respectively. Each
explain response located the corresponding declaration. The AILANG release
returned a top-level `ERROR` code in each diagnostic and embedded positions
in the message. The receipt distinguishes those messages from structured
line and column fields. See [review VII](../../../../docs/AILANG-SEVENTH-REVIEW.md)
for full response costs and scope.
