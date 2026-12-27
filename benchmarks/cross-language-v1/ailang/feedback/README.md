# Interactive feedback latency

This offline benchmark generates 32 distinct source states per language, with
32 extra declarations and alternating valid and type-invalid edits. It obtains
an independent full and brief SEMAPRAX check for every state, validates their
status, diagnostics and projection, and binds each full response to its source
and verified revision where present. Four rotated passes then measure the
resident full and brief edit streams and individual AILANG checks. Each stream
waits for the complete LF-terminated response and checks it against the exact
independent response before sending the next frame. Missing, reordered or
changed responses, trailing output, source drift and tool drift refuse the run.

Use trusted local absolute executable paths and an existing absolute SSD scratch
directory. As with the neighboring benchmarks, run in a host sandbox that
denies network and home access; a temporary HOME alone does not provide that
confinement. Python dependencies are those imported by the neighboring rename
and session drivers. No network access is required by this driver.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/feedback -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/feedback/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/feedback.json"
```

The single JSON receipt records tool, driver, source, frame and reply digests,
raw nanosecond timings and medians of per-pass cumulative totals at each prefix from 1 through
32 responses. The first stream frame includes process launch; later
frames measure from request write to the response LF. The first lower prefix is
the first of those sampled cumulative medians where SEMAPRAX is lower than
AILANG, or null. It is not an interpolated crossover or a pass threshold.

AILANG file creation is excluded from timing, while each `check --json` process
launch and completion is included. SEMAPRAX receives stdin and AILANG reads a
file; executables also have different builds and transports. These results do
not measure a warm AILANG session and cannot attribute timing differences to a
single cause. This fixture is not a general language or editor benchmark.

See the [first run](local.json) and [independent repeat](replay.json).
Compare all non-time fields exactly. Recompute each cumulative median from
`wall_ns` before interpreting `first_lower_prefix`.

## Complete resident requests

[The paired request receipt](resident-cost.json) reconstructs all 32 SEMAPRAX
sources and original request frames from both archived runs. The new sender
chooses between a single covering range and disjoint line edits for each
successive pair. Both plans recover every original buffer exactly. The client
reads the initial file separately and receives the other 31 strings as one
array. The plan is local. Wire totals include the initial source, each digest
and all 32 line feeds. Each message is tokenized separately.

| Input or output | UTF-8 bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Client candidate array | 44,973 | 20,445 | 20,445 |
| Original covering plan | 43,819 | 20,171 | 20,172 |
| Sender plan | 1,454 | 734 | 735 |
| Original wire | 47,548 | 22,058 | 22,057 |
| Sender wire | 5,183 | 2,621 | 2,620 |

On the tiny change from `abc` to `zbc` both plans use 88 bytes and both
streams use 96 bytes and 48 tokens with either encoding. The sender chooses
by serialized length. Token savings depend on the input. This replay measures
requests only and says nothing about replies, billed usage, latency, or the
current AILANG implementation.

With tiktoken 0.12.0 and both pinned encoding tables available offline, run
from the repository root.

```sh
dir=benchmarks/cross-language-v1/ailang/feedback
python3 -IB -m unittest discover -s "$dir" -p test_resident_cost.py
python3 -IB "$dir/resident_cost.py" | diff -u "$dir/resident-cost.json" -
```
