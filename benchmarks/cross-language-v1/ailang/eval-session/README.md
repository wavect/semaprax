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
