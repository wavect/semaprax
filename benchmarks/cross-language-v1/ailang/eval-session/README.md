# Editing imports in a checked expression session

Run these two probes from the repository root with an absolute compiler
path and an existing private scratch directory on a local filesystem.
They use Python 3.11 or later and POSIX process accounting.

```sh
p=benchmarks/cross-language-v1/ailang/eval-session
python3 -IB "$p/control.py" --compiler "$SPX" --scratch "$WORK"
python3 -IB "$p/measure.py" --compiler "$SPX" --scratch "$WORK" --repeats 2
```

[AILANG's constructor issue](https://github.com/sunholo-data/ailang/issues/3111)
motivated the test with an imported alias and a colliding local variant.
Both measured paths run SEMAPRAX. The [shop](../../../../tests/projections/eval_session/shop)
imports a variant as `Figure`. A retained definition calls through a
second function to the imported `scale`. The last edit adds another
variant called `Shape` while the first one remains reachable.

The script repeats the regression at one path, requires identical replies
and checks exported modules with fresh compiler processes. It compares
diagnostics and outcomes including a failing precondition. Timings use a
separate warm-up and alternate the order of the two paths. The cold path
checks an edited Project, then checks and interprets its exported standalone
module in two more processes. It gets those exact bytes in advance. Timings
exclude file preparation and the cost of obtaining those exports. The
session path times the edit, replay of the retained definitions and a
separate evaluation. It still checks the Project on both requests.

## Local measurement

On macOS arm64, a development build ran two repetitions on 1 January 2027.
The executable digest was
`sha256:c14a766c9490233a38ceb17611a8ad31201fdb1fc089f0222dc5b78f24b05d1f`.
All 112 replies reproduced exactly and all nine exports passed
`fmt --check`. The control probe passed the deadline, cancellation, late
cancellation, duplicate-field and terminal cases.

| Edit | Session ms | Cold ms | Session bytes | Cold bytes |
| --- | ---: | ---: | ---: | ---: |
| Imported function | 110.0 | 85.5 | 882 | 2,712 |
| Selected function | 105.4 | 82.3 | 897 | 2,564 |
| Imported contract | 105.2 | 85.8 | 1,130 | 2,879 |
| Local variant | 120.1 | 92.2 | 1,349 | 3,487 |

Median startup was 61.9 ms. Peak RSS reached 74,464 KiB for the session
and 71,232 KiB for the cold path. The four edits exchanged 4,258 bytes
in the session and 11,642 bytes in the cold path. All four session edits
were slower in this sample.

Bytes include both directions. For the cold path they count the edited
source, the exported module and the three processes' output. For the
session they count JSON lines for the edit and evaluation. Startup,
binding setup, arguments and files read by the compiler are excluded.
Peak RSS is the largest individual child peak in each path. The numbers
do not establish a speed advantage across workloads. The JSON report
includes per-run timings and SHA-256 digests of the executable, script and
input files. The [protocol](../../../../docs/EVAL-SESSION-V1.md) documents
limits, edit history and cooperative cancellation.

## Edit and evaluate in one request

Use [`edit_eval`](../../../../docs/EVAL-SESSION-V1.md#project-sessions)
to keep a change only when its result succeeds. Replay, evaluation and
the final loader recheck share one held Project revision. The compiler
links the replay entry directly because its final value is always the
compiler's own zero. For the expression it tries a printable annotation
or `i64` first. The checked binding must have that exact type. A miss
falls back to normal type discovery and can add a link.

```sh
python3 -IB benchmarks/cross-language-v1/ailang/eval-session/combined.py \
  --compiler "$SPX" --scratch "$WORK" --repeats 12
```

The [local measurements](combined-macos-arm64.json) include fixture and
script digests, all samples and per-edit percentiles. The optimized compiler
on macOS arm64 used release opt-level 2, 64 codegen units and LTO off.
Its executable digest was
`sha256:f21ec2d45277e60c574d3ffbd69b1a5c800ab6aa1b04df36c2be57dd355c4fb0`.

All four timed expressions return `i64`. The contract edit now uses a
valid call. Refused calls and fallback types are checked separately.
The 16-module fixture extends the five-module shop with a linked chain
of 264 functions. Each of the six orders of the three methods ran twice,
with reversed workload order on the second pass. The table pools 48
edits per row. Time is in milliseconds. Bytes cover four edits, and RSS
is the largest observed peak of any individual child in KiB.

| Modules | Method | Edit p50 | Edit p95 | Open p50 | Two bindings p50 | Bytes | Max RSS |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 5 | combined | 12.28 | 14.06 | 15.41 | 14.35 | 2,649 | 35,664 |
| 5 | separate | 17.81 | 20.36 | 15.58 | 14.27 | 4,085 | 35,776 |
| 5 | cold | 33.53 | 36.18 | — | — | 11,509 | 33,552 |
| 16 | combined | 93.88 | 96.57 | 76.94 | 90.98 | 2,649 | 44,448 |
| 16 | separate | 126.57 | 129.77 | 76.85 | 91.19 | 4,085 | 44,704 |
| 16 | cold | 107.91 | 113.01 | — | — | 12,255 | 39,936 |

The cold method includes three process launches and uses precomputed
exports, as in the earlier comparison. Separate requests and combined
requests use this same executable. Each checks the edited Project once.
For these results the combined method needs one load and two entry links,
versus two loads and three links for separate requests. These are counts
from the code paths. File authentication, rechecking and reads are included
in the timings. As a separate reference, reading the warm files once from
Python took 0.078 and 0.232 ms at the median. No time was
subtracted. This local result does not predict speed on a different
machine or when type discovery needs the fallback.
