# Paired checkout repair

Both fresh first replies repaired both faulty modules. The complete SEMAPRAX
exchange used 172 more visible tokens. One pair on two integer thresholds
cannot establish a general repair rate or a performance ranking.

| Application | Input | Reply | Public | Hidden | Time through first correct reply |
| --- | ---: | ---: | ---: | ---: | ---: |
| [AILANG](trials/ail.txt) | 269 | 16 | 1/1 | 6/6 | 13.26 s |
| [SEMAPRAX](trials/spx.txt) | 441 | 16 | 1/1 | 6/6 | 18.02 s |

Both cl100k_base and o200k_base gave these counts. The
[AILANG](trials/ail.receipt.json) and [SEMAPRAX](trials/spx.receipt.json)
receipts count the whole prompt including filenames, manifest where needed,
and source. Per-file standalone counts are a breakdown and must not be added
again. Neither task provided a proof, diagnostics, additional context or a
retry. Those components cost zero. Provider framing, internal instructions
and reasoning tokens are unavailable. These are visible token counts only.

## Collection

On 2026-12-31 two fresh agents received the separate saved prompts with no
parent conversation, one at a time, AILANG first. Both used GPT-6.3 Astra
at low effort with one response, no tools and a 4096-byte reply limit.
[Clock observations](trials/collection.json) bracket orchestration including
prompt transmission, scheduling and observation of the answer. Offline
evaluation follows the timed window. The numbers are upper bounds for the
first correct submission. The model saw one public example and no hidden
cases. No manual changes, failed submissions or retries occurred.

The saved [reference](fixed.json) and [overfit](overfit.json) controls
ran separately before collection. Both languages passed all seven reference
cases. Equality at the two boundaries passed the public example but failed
three of six hidden combinations in both languages. These [control runs](controls)
do not count as model trials. The raw first replies match the reference
expressions. Scoring accepts only boolean literals and parameter comparisons
against bounded constants. This measures a constrained two-module repair.

## Offline replay

Use Python 3.11 or later with tiktoken 0.12.0 and both encodings cached.
Provide absolute SPX and AILANG executable paths, a private TMPDIR, and
TIKTOKEN_CACHE_DIR. The local run used SEMAPRAX from 16ef3bf14b and AILANG
1.10.0. The supplied macOS wrapper expects the executable inside a readable
location on the external volume and isolates the temporary fixture.
Use a sandbox suitable for your host when running elsewhere.

```sh
export AILANG_WRAPPER="$PWD/sandbox-macos.sh"
for lang in ail spx
do
  python3 -IB score.py prompt "$lang" | cmp - "trials/$lang.txt"
  python3 -IB score.py score "$lang" "trials/$lang.reply" --verify "trials/$lang.receipt.json"
  python3 -IB score.py score "$lang" fixed.json --verify "controls/$lang-fixed.json"
  python3 -IB score.py score "$lang" overfit.json --verify "controls/$lang-overfit.json"
done
```

Exact verification includes compiler executable, wrapper, scorer and source
hashes. With different binaries omit `--verify` and compare the case results
and costs separately. The scorer records a failed semantic comparison as
`status: failed`. Invalid reply shapes and replay drift stop evaluation.
