# Checking a rename, a type error and a repair

The [local observations](local.json) cover two pairs of programs. One has
32 extra declarations between the renamed function and its callers. Three
ranges change `score` to `estimate` in one round. The next round passes
`true` instead of an integer and the final one restores the integer.
The repaired bytes must equal the renamed bytes.

Use the [local setup](../README.md#local-setup) and a private executable
scratch directory. Use a host sandbox denying home and network access.
The trusted compilers, Python environment, tokenizer assets and source
tree must already be readable. No driver downloads tools.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/rename -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/rename/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/rename.json"
```

## What crosses each boundary

- `raw` counts independent source submissions. SEMAPRAX `batch_requests`
  includes the single-item JSON array for full checks.
- `simultaneous` counts the initial array and LF, then every edit frame with
  the prior source digest, all ranges, replacement strings and LF.
- `resident` counts the entire request to the [local client](../../../../scripts/check_edits/README.md).
  The caller has already supplied the initial file. The request sends its
  digest once and includes all three rounds. `cover` sends one covering
  range per round, including any intervening source. The driver requires
  both plans to reconstruct every expected state. To price sending the
  initial file separately, add `raw[0]`. Local compiler traffic is separate.
- `replies` records AILANG file-check JSON or SEMAPRAX brief replies for
  all four states. `full_replies` records complete SEMAPRAX batch replies.
  The client must return the exact one-shot bytes in both modes. AILANG
  receives reconstructed files through its real CLI. Its compact requests
  model equivalent transport to a client. They do not measure an AILANG
  compiler edit API.
- `prior_rows` repeats the [review VIII histories](../edits/local.json).
  It requires exact previous source, framed edit and check reply costs and
  hashes. `base` counts the original raw file. These histories exercise a
  single edited expression and a different error from the rename experiment.

## Timing

`wall_ns` contains four passes rotating AILANG, full SEMAPRAX, the
full edit stream and brief SEMAPRAX. Each independent lane contains four
cold elapsed times. Sum per pass before computing medians. AILANG input
file creation and independent request encoding are outside those timers.
The stream timer includes reading and rechecking the base, reconstructing
the edits in Python, one compiler launch, four complete results and output
validation. It excludes Python startup and preparing the plan. Timings
use one local host with a development SEMAPRAX compiler and release AILANG.
Do not use these numbers as thresholds or production predictions.
