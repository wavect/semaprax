# Seeded wrong-value probes (#3174)

Each fixture computes its expected value outside SEMAPRAX. Agreement
among engines alone would miss a shared lowering error. These are small
calculations without permits, so the CLI prints the result and exits
successfully. A nonzero process status is a refusal or process failure.
It cannot satisfy an expected integer.

| Fixture | Independent calculation | Expected | Interpreter | Native | Web, twice |
|---|---|---:|---:|---:|---:|
| [Rows](rows.py) | A dictionary keyed by integer, folded in sorted order after deleting and reinserting keys during two outstanding writes | 99 | 99 | 99 | 99, 99 |
| [Receivers](receivers.py) | Closed forms for interleaved digit updates on independent counters, using both boolean branches and two generic instances | 65 | 65 | 65 | 65, 65 |
| [Provider](provider.py) | Two digits of distinct parity, ordered by the tuple layout and the consumer's argument permutation | 92 | 92 | 92 | 92, 92 |

The [recorded inputs and results](results.jsonl) cover only seed 3174,
using Python 3.15.2, compiler `26a965b5c` on macOS arm64, Clang and
Node v24.15.0. All nine comparisons rejected an expected value changed
by one using the same output bytes. A repeated Web call reuses one
instance. Project bytes are hashed after canonical formatting. The two
single files are used as generated. During development an explicit
`self: Counter` parameter refused mutation with SPX-U107 (#3175). The
receiver fixture uses the admitted bare `self`.

From this directory, with a matching CLI and an existing writable scratch
directory, run

```sh
python3 -IB replay.py --compiler "$SPX" --scratch "$scratch" --seed 3174
```

Use `--only rows`, `--only receivers` or `--only provider` for one
fixture. The driver leaves sources and Web packages in fresh scratch
subdirectories. It stops at the first discrepancy and names the seed.
Change the seed to explore other constants and permutations. The
bounded outputs can collide, so passing is evidence for these examples
only. The harness executes trusted local generators and compiler output.
