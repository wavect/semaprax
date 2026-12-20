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
