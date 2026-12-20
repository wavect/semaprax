# Local AILANG and SEMAPRAX diagnostic wires

This bounded comparison runs the pinned AILANG v1.1.0 `ai-check --no-verify`
against a boolean returned from an integer function. It requires the complete
stdout bytes to equal the retained observed type-error output, including the
solver-availability field, and checks exit 1. Valid and parser-error AILANG
controls have exact expected exit categories. The AILANG executable is trusted;
its hash and version output hash identify the local run, not build provenance.

The SEMAPRAX side generates standalone modules with 1, 16 and 128 independently
identified functions returning a boolean where i64 is required. Each source
includes an emoji before the diagnostics. `editor-buffer check` supplies the
complete diagnostic list. Successive `editor-buffer explain OFFSET 700`
responses must remain within 700 bytes including LF, preserve exact list order
and status, and reassemble every diagnostic. The script independently checks
byte spans, UTF-16 line/column positions, excerpt boundaries and text, counts,
continuation offsets, source hashes and whole-input error count. A valid module
and a parser error exercise both check and explain as controls.

The report counts full AILANG response, SEMAPRAX full check, first explain page
and the sum of all explain pages using exact UTF-8 bytes and two pinned cached
vocabularies. Different fixtures, protocol fields and semantics make this a
wire comparison, not a proof of equivalent diagnostic quality. Request bytes,
model prompts, reasoning, runtime and compiler builds are excluded. Results are
local observations only. The command uses an SSD temporary directory, isolated
HOME/TMPDIR, inherited PATH and `GOMAXPROCS=1`; it invokes no full quality gate.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/diagnostics -p 'test_measure.py'
python3 -I -B benchmarks/cross-language-v1/ailang/diagnostics/measure.py --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_SCRATCH"
```
