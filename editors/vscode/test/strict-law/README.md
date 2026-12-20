# Real strict-law Project snapshot regression

This opt-in test installs a temporary selected policy using the public Rust API,
then verifies that generic Project query refuses the selected root, runs the
explicit `--inspect-project` query, and exercises the VS Code snapshot adapter.
It checks that selected input and source drift invalidate a captured result.
The fixture selects an SMT evidence requirement but does not run a solver, prove
its law, authorize protected execution, or publish a Project change.

Use a freshly built matching `libsemaprax` rlib and compiler from this worktree;
the dependency directory must be from the same Cargo build. Place the driver
and scratch directory on the external SSD. Run these commands serially from the
repository root, substituting the exact prebuilt artifact paths:

```sh
export STRICT_LAW_DRIVER="$PWD/target/rattle-opt/tmp/strict-law-driver"
export SEMAPRAX_EDITOR_BUFFER_TMP="$PWD/target/rattle-opt/tmp"
export SPX="$PWD/target/rattle-opt/debug/semaprax"
mkdir -p "$SEMAPRAX_EDITOR_BUFFER_TMP"
rustc --edition=2021 editors/vscode/test/strict-law/driver.rs \
  --extern semaprax="$PWD/target/rattle-opt/debug/deps/libsemaprax-REPLACE.rlib" \
  -L dependency="$PWD/target/rattle-opt/debug/deps" -o "$STRICT_LAW_DRIVER"
node --test editors/vscode/test/strict-law/strict-law.test.js
```

The Node test creates and removes only its own fresh scratch directory. It
requires the driver and compiler explicitly, so missing integration inputs fail
instead of silently skipping the regression. The before/after checks do not
lock files and cannot detect a transient change restored between observations.
