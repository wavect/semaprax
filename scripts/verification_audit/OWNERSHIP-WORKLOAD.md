# Check nested moves and early return across targets

The seven [focused checks](ownership-macos.json) passed on macOS arm64 with
development compiler digest `c8b56e201844` and Node 24.15.0. All three
targets returned 82. The admitted ownership rules are unchanged (#3986).

```sh
python3 -IB scripts/verification_audit/ownership_workload.py \
  --compiler "$SPX" --scratch "$EMPTY_SSD_DIR" --node "$NODE"
```

Running it executes the compiler, Clang and the generated programs locally.
Use trusted tools, with Clang on `PATH` and an empty scratch directory outside
the checkout. Success prints one JSON row and exits zero. The first failed
check is named on stderr and exits one.

## What it checks

| Fixture | Check |
| --- | --- |
| [`valid.spx`](ownership/valid.spx) | `settle` moves `packet.left.payload`, may return early, then moves `packet.right.payload`. The interpreter, native C and Node Wasm must each print 82. |
| [`reuse.spx`](ownership/reuse.spx) | Borrowing the record after a nested partial move is `SPX-O109`. |
| [`branch_reuse.spx`](ownership/branch_reuse.spx) | Moving a field again after one branch moved it is `SPX-O110`. |

- Each refusal must be the only error, sit on the conflicting use and name the
  line of the transfer as its one related location.
- The formatter must converge. It rewrites the guard return as a value `if`.
  The interpreter must return the same value for both forms, and their graphs
  must list the same cleanup paths.
- In the graph, every exit of `discard` and `settle` must finalize envelope
  leaves in the order trailing, right, left, without listing one twice.
  `discard` covers all three. The two paths in `settle` share a result exit
  with guarded drops of trailing and right. The check also matches the
  four failure exits, their guard numbers and the byte drop lifecycle.
- Node must refuse the program with two live `Bytes` entries and complete four
  calls in one instance with three. Owned entries therefore cannot accumulate.

## Limits

- The graph gives planned cleanup order. The check observes no individual
  drop at run time. Reads occur on the projected fields before transfer.
  Moving the read into `consume` introduces a different loan on its parameter
  that the nested graph projection rejects with `SPX-G410`.
- The interpreter and native runs compare values only. Native allocation
  settlement for nested records is covered by
  `tests/owned_data/nested_owned_record_runtime.rs`.
- The fixtures use `Bytes` because reading a `string` field copies it and
  native and Wasm builds refuse `resource` values.
- Variants, generic collections, loops, reinitialization, checked failure and
  cross-package calls are not covered. Neither is an application that needed
  manual ownership plumbing. These parts of #3986 remain open.
