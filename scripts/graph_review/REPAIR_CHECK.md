# Read-only repair checks

`repair_census.py --compiler /absolute/semaprax` checks one live reproduction
for each of the six admitted standalone suggestion diagnostic codes. It
compares actual diagnostics and byte spans, independently applies edits, checks
preview bytes and runs the compiler on the candidate. Coverage is limited to these specific examples.

`repair_check.py --compiler /absolute/semaprax --before /absolute/a.spx
--after /absolute/b.spx` checks two supplied standalone buffers. It lists
cleared, persistent and new **error codes** as sets alongside the complete
compiler diagnostics and candidate validity. The same code can describe
multiple causes. A persistent code does not establish the same failure.
Warnings remain in the full diagnostics. Exact input and executable bytes are
bound and rechecked. Both commands accept `--verify /absolute/report.json` to
recompute and compare the entire report, refusing stale evidence without output.
They write no source files and do not infer intent, behavioral equivalence,
project resolution or binding preservation. Use a trusted compiler.

For live tests set `SPX` to its absolute path and `TMPDIR` to private SSD
scratch, then run each focused Python unittest module separately.

For automated acceptance add `--require-cleared SPX-P001` and pass it again
on replay. The target uses `SPX-`, one uppercase ASCII letter and three digits.
Exit 0 with `cleared` requires the requested error in the original and a valid
candidate. Exit 4 (`absent`) takes precedence when the original lacks the
error. Exit 3 (`invalid`) includes cases where the requested error disappeared
but another error surfaced. All three return a report with the target and
decision. Without the option, exit 0 means the comparison ran. Refusal,
including a changed target or decision on replay, exits 1 without a report.
Argument parsing errors exit 2.

Supply UTF-8 files of at most 262,144 bytes each. The checker reads at most
16 MiB plus one overflow byte of compiler output per invocation from a
temporary file, and rejects reports above 16 MiB. This bounds parsing and
publication, not temporary disk writes by the trusted compiler. The timeout
is 60 seconds per invocation. Diagnostics use half-open UTF-8 byte spans.
