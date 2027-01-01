# First launch on macOS

For a quick edit and run of an interpreter-supported command, use
`semaprax run probe.spx`. This checks the current source on each invocation.
For the three one-line output changes here it returned the expected new
text in **21.7–22.4 ms** through process exit. To check native behavior,
build the current input to a fresh path. Run that same verified executable
again while its inputs and build environment remain unchanged. The native
repeat launches reached first output in **4.0–5.5 ms**.

```sh
"$SPX" run probe.spx
out=$(mktemp -d "$SSD_SCRATCH/launch.XXXXXXXX")
"$SPX" build probe.spx --target native -o "$out/probe" && "$out/probe"
```

A changed source requires a new native build. These commands exercise
different backends. Always check the target you plan to ship. The test
uses private scratch space and performs no signing, quarantine, permission
or system policy changes.

## Where the delay occurred

[Paired measurements](launch-macos.json) on an Apple M3 Pro running
macOS 26.5.1 from an external SSD, with the
[SEMAPRAX debug compiler](https://github.com/wavect/semaprax/commit/cb8b24cd87)
and Apple Clang 21.0.0. Each edit changed the literal in the only output
line. The corresponding C command calls `puts`. Times below are milliseconds.
Build time is separate. All process times start immediately before Popen.

| Output | Route | Build | Popen returned | First byte | Process exited | Repeat first bytes |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| ready-41 | native | 176.07 | 0.87 | 369.59 | 370.28 | 5.25, 4.17 |
| ready-41 | Clang | 56.21 | 1.06 | 304.16 | 304.86 | 5.16, 4.19 |
| ready-41 | run | — | 3.89 | 21.23 | 22.40 | — |
| ready-42 | native | 138.07 | 0.92 | 308.79 | 309.48 | 5.50, 4.42 |
| ready-42 | Clang | 47.58 | 0.97 | 291.46 | 291.88 | 6.88, 4.36 |
| ready-42 | run | — | 3.64 | 20.71 | 21.70 | — |
| ready-43 | native | 120.45 | 0.90 | 296.98 | 297.69 | 5.47, 3.95 |
| ready-43 | Clang | 53.36 | 1.04 | 308.73 | 309.40 | 5.91, 4.36 |
| ready-43 | run | — | 4.51 | 21.10 | 22.16 | — |

The first byte includes program work and pipe scheduling. In a separate
[Clang control](entry-macos.json) the first executable statement samples
the same monotonic clock as the parent. Popen returned in **0.98 ms**,
the program entered main at **325.91 ms** and the parent observed process
completion at **326.75 ms**. Repeating that binary reached main in
5.33 and 3.99 ms. Thus the delay can occur before application code starts
even with SEMAPRAX absent. This does not isolate a particular OS service
or explain all differences between executables. The remaining native
[build cost](https://github.com/wavect/semaprax/issues/3918) is separate.

## Reproduce

Use Python 3.11 or later, trusted absolute compiler paths and a private
scratch directory on an executable volume. Run these commands separately.

```sh
dir=benchmarks/cross-language-v1/ailang/warm
python3 -IB "$dir/launch.py" --compiler "$SPX" --clang /usr/bin/clang --scratch "$SSD_SCRATCH"
python3 -IB "$dir/entry.py" --clang /usr/bin/clang --scratch "$SSD_SCRATCH"
```

The [paired runner](launch.py) alternates build order, checks all 21 exact
outputs and verifies input and executable hashes before each native launch.
The repeat case reuses the already built artifact. It measures no compiler
cache lookup. The [entry probe](entry.py) builds one separate C control.
OS caches were left intact. A rerun may encounter previously seen code,
even at a fresh path. The observation is limited to this machine and run.
