# Checked indexed updates

[updates.spx](src/updates.spx) provides reusable borrowed-vector operations.
[app.spx](src/app.spx) consumes them as a small histogram and ordered reduction.
The project tests and independent [Python reference](reference.py) cover the
same examples.

`replace` performs last-write-wins replacement on `i64`. `combine` calls a pure
`fn(i64, i64) -> i64` with the current destination and the next update.
`scatter_add` adds `f64` values. Repeated and unsorted destinations are
processed in input order. Empty updates return a copy of the base. Inputs are
borrowed and never changed. Each base and update count is bounded at 4096.
indices and values must have equal lengths. All indices are checked before any
callback or output copy. Returned status 1 means shape or limit, 2 means invalid
index, and 3 means a nonfinite float input or intermediate sum. Status 0 returns
the entire output. All nonzero statuses return an empty vector. Shape/limit
precedes index, which precedes nonfinite validation. Integer callback arithmetic
uses ordinary checked `i64` semantics. Overflow or another callback failure
aborts execution rather than returning a status. Callbacks must be pure and
should be total for admitted arguments. Float addition is sequential, with no
reassociation. Overflow to infinity and NaN are refused. A late invalid index
therefore wins even when an earlier callback would fail.

Validation and application use linear work in base length plus update count,
and at most one base-sized output vector. Failure after float arithmetic clears
that vector before returning. This describes source-level work and payload, not
a measured runtime or backend allocation guarantee.

## Focused checks

```sh
python3 examples/indexed-updates/reference.py
semaprax test examples/indexed-updates
semaprax run examples/indexed-updates --native
semaprax build examples/indexed-updates --target web -o "$WORK/site"
SPX=/absolute/path/to/semaprax python3 examples/indexed-updates/measure.py
```

All seven project checks passed locally. The entry returns 0 when all the
comparisons pass. The native run and two calls to `semaprax_main` on the same
WebAssembly instance returned 0. The independent Python checks passed.

[measure.py](measure.py) combines updates at one repeated destination. Each
count includes constructing the input and checking that the base stayed
unchanged. Increasing the base by 480 adds 13,920 interpreter steps at
either update count. Another 480 updates cost 32,640 steps at either base
length. This measures the i64 callback route only.

| Base length | 32 updates | 512 updates |
| --- | ---: | ---: |
| 32 | 3,215 | 35,855 |
| 512 | 17,135 | 49,775 |
