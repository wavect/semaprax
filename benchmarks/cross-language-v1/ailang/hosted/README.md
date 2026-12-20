# Local AILANG and hosted SEMAPRAX operation budgets

This opt-in experiment runs the eight actual AILANG programs from the sibling
`budgets/compare.py` (`exact`, `over`, `atmin`, `both`, `zero`, `under`, `two`,
`usercall`), and checks each exit, stdout and expected budget diagnostic using
that module's existing validators. For each case it independently checks a
SEMAPRAX source and runs a trusted Rust driver against the hosted command
interpreter's budget API. The same one or two output operations use an
explicit `stdin` of `A\n`, `byte_range` and `stdout_append`. The usercall case
sets a minimum-only budget on a separate helper frame.

The comparison asserts each SEMAPRAX counter, budget-failure kind, scope,
limit, bounded event, truncation flag, returned value and published output.
It checks usage separately from publication. On a later failure the hosted
interpreter discards both staged output streams, while the observed AILANG
run can already have printed a line. In particular AILANG's observed
minimum-only underruns are reported as observed, and SEMAPRAX's minimum-only
success is reported separately. These are language/runtime-specific semantic
operation counts. OS writes and backend equivalence are outside this comparison.

Compile `driver.rs` against the same freshly built SEMAPRAX library as the
selected compiler, using the trusted exact artifact paths. The caller must
establish that linkage. The comparison hashes both executable and driver
source but cannot authenticate which library was linked into the executable.
All paths must be absolute. Scratch must exist on the external SSD. Run one
command at a time.

```sh
rustc --edition=2021 benchmarks/cross-language-v1/ailang/hosted/driver.rs \
  --extern semaprax="$RLIB" -L dependency="$DEPS" \
  -o "$SSD_TMP/hosted-budget-driver"
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/hosted -p 'test_*.py'
python3 -I -B benchmarks/cross-language-v1/ailang/hosted/compare.py \
  --compiler "$SPX" --ailang "$AILANG" --driver "$SSD_TMP/hosted-budget-driver" \
  --scratch "$SSD_TMP" > "$SSD_TMP/hosted-budget-pair.json"
```

The deterministic JSON binds both source variants, the independently checked
SEMAPRAX source, driver output, both compilers, the driver executable and source,
the AILANG case helper, this script and the surface-audit helper. Binaries and
source snapshots are checked for drift. Child invocations are sequential and
run with isolated HOME/TMPDIR and a timeout. No event contains argument or
transcript bytes. The comparison separately records the expected tiny published
fixture output. The [local evidence](local.json) covers the reference interpreter only.
Native and Wasm budget enforcement and general performance remain untested.
