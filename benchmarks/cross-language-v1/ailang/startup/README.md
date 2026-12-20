# Matched check startup observations

This measures the same two programs with two explicitly supplied SEMAPRAX
binaries. Four passes rotate the four cold lanes (previous/current full and
verdict checks). Each pass also starts a full session per binary and sends
four identical one-item frames; the first timing includes process launch and
the other three measure subsequent replies. Cold timing includes launch and
completion. Session timing ends at the response LF. The receipt contains raw
nanoseconds, binary and driver hashes, source, request and reply hashes,
revision and the session arguments. The binaries are identified by their hashes.
These observations cover the tested invocation only.

Every full response must have the expected source digest and a valid verified
footer. Verdicts bind the exact request and preserve full diagnostics. Full and
verdict bytes must match across binaries and all passes, and every session reply
must exactly match its corresponding cold full response. Missing observations,
drift, timeouts, excess output and nonzero process statuses reject the run.

Use trusted absolute paths to both binaries, an existing private SSD scratch
directory and Python 3.11 or newer. Use a host sandbox denying network and home
access; scratch HOME and timeouts alone do not provide confinement.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/startup -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/startup/measure.py \
  --previous "$OLD_SPX" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/startup.json"
```

## Interpreting the profile

[The local receipt](local.json) compares the review VII development binary
with this branch. To locate cold work on macOS, launch the prior binary with
`check --session-json` and keep stdin open. Start `sample PID 1 1 -file PATH`,
send one LF-terminated JSON array containing the simple integer program and
read the response. Leave the session idle until sampling ends so symbols
remain available. Count only the active compiler worker. Exclude the joining
thread and waits for input. Timing trials run independently, without a sampler.

One sample of the prior binary used the equivalent single-line source
`module probe; @id("app.main") fn main() -> i64 { 42 }`. All 232 samples under
the first revision pass reached the integer formatter. Of those, 179 entered
the handoff side and 53 entered the integer candidate. The call tree includes
both independent derivations and HIR validation. The same renderer definitions
were translated separately when assembling the five handoff terms.

[The handoff contract](../../../../docs/KERNEL-ZERO-RUNG-TWO-OWNED-HANDOFF-V1.md)
describes the exact source and entry comparison now required for reuse.
The original development binaries use an unoptimized compiler crate. The
release profile's single codegen unit and thin LTO were outside this
memory-limited run. The two builds also differ in their parser and CLI.
No percentage here isolates the cache change from all other changes.
