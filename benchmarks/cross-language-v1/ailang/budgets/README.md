# Local AILANG runtime and SEMAPRAX static effect budgets

[This run](local.json) executes eight AILANG v1.1.0 examples with the IO
capability granted. Each uses one or two `println("A")` calls. The trial
checks the exit status, exact stdout and budget diagnostic.

| AILANG annotation | Calls attempted | Lines printed | Outcome |
| --- | ---: | ---: | --- |
| `@limit=0` | 1 | 0 | Exhausted |
| `@limit=1` | 1 | 1 | Success |
| `@limit=1` | 2 | 1 | Exhausted |
| `@limit=2` | 2 | 2 | Success |
| `@min=1` | 1 | 1 | Underrun, reported 0 |
| `@min=2` | 1 | 1 | Underrun, reported 0 |
| `@min=1 @limit=1` | 1 | 1 | Success |
| `@min=1` on helper | 1 | 1 | Underrun, reported 0 |

In the [reviewed development source](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/effects/budget_frame.go#L95-L144)
the charge loop increments only frames that have a limit. The minimum
check reads the frame's counter. This is consistent with the separate
release observations. Other releases, effects and backends may differ.

SEMAPRAX checks a source containing a single `stdout_write` of bytes
`[65, 10]` without executing it. A two-write control must fail with
`SPX-T269`, so it never receives a static verdict. For the one-write
fixture the [operation review](../../../../scripts/graph_effects/README.md)
checks eight policies. The upper bound and normal-return lower bound
both equal one. Maximum zero is too low. Minimum two is impossible
with or without maximum two. Minimum one passes with or without a
maximum. These bounds cannot prove termination or enforce a runtime
budget.

All binaries must be trusted absolute paths and scratch must be an existing
private SSD directory. Child runs are sequential, with isolated HOME/TMPDIR,
inherited PATH and `GOMAXPROCS=1`. The report binds source, tool, graph and
policy-report hashes. It is local evidence and authorizes nothing. It invokes
no full quality gate.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/budgets -p test_compare.py
python3 -I -B benchmarks/cross-language-v1/ailang/budgets/compare.py --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/budget-comparison.json"
```
