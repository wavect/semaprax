# Check nested moves and early return across targets

The seven [focused checks](ownership-macos.json) passed on macOS arm64 with
development compiler digest `2a5b368b7df5` and Node 24.15.0. All three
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

## Read after transfer

Add `--flat-helper` to run [the other placement](ownership/flat_helper.spx).
Before #4011 the interpreter returned 82 but graph export refused this program
with `SPX-G410`. The [six checks](ownership-helper-macos.json) passed with
the same development compiler as the original workload. Both programs return
82 on all three targets. [Graph v87](../../docs/NESTED-OWNED-BYTE-RECORDS-V1.md#graph-v87-and-a-separate-byte-reader)
reports the helper's two related loans on its owned parameter. The original
program still selects v27. Use `context` with `--direction forward` for the
bounded v2 context. The older context refuses the combination.

Two [integration tests](../../tests/cleanup_backends/shared_loan_source.rs)
passed when compiled directly against that build. They exercise changed
graph bytes, forged HIR, reversed cleanup order, unsupported sibling loans,
the frozen evidence refusal and retained v27 output. The private Rust test
for detached, incomplete and native function sets has not been run.

## Observe individual buffer releases

The [local trace](ownership-traces-macos.json) used the development
compiler `eba04e67d805` and its matching library on macOS arm64. The
[driver](ownership_traces.py) ran the flat helper and a second case where
the first call to `consume` overflows after it has taken the left payload.
The interpreter, native code and Node Wasm all returned 82 for the normal
case and reported addition overflow (arithmetic code 1) for the other.
The native output slot retained its sentinel on failure.

The left, right and trailing buffers contain `[7]`, `[5, 6]` and `[1, 2, 3]`.
The first byte identifies the field within each call. Every column below
records the actual release order. The observers require all three buffers
to be released before the next record is constructed.

| Path | Clang -O0 | Clang -O2 | Node Wasm |
| --- | --- | --- | --- |
| Early return | 7, 1, 5 | 7, 1, 5 | 7, 1, 5 |
| Normal return | 7, 5, 1 | 7, 5, 1 | 7, 5, 1 |
| Whole record discarded | 1, 5, 7 | 1, 5, 7 | 1, 5, 7 |
| Callee overflow after transfer | 7, 1, 5 | 7, 1, 5 | 7, 1, 5 |

The [native probe](ownership/observe.c) wraps allocation and release calls
around the C11 output of [the matching library](ownership/emit.rs). The
[Node probe](ownership/observe.mjs) wraps the byte imports at instantiation,
calls the generated host operations and verifies each dropped handle is
unreadable. Both compare live identities and payloads and reject missing,
repeated or unexpected releases. These observations cover this fixture's
byte owners. They do not measure other allocation classes or prove when
JavaScript collects memory.

Use a trusted CLI and its `libsemaprax-*.rlib` from the same Cargo build.
Set `RLIB` to that exact file in the build's `deps` directory. Run from the
repository root with empty external scratch. The report hashes the supplied
tool files, including any toolchain launchers. It does not authenticate
their installation or establish that the CLI and library came from the
same build.

```sh
python3 -IB scripts/verification_audit/ownership_traces.py \
  --compiler "$SPX" --rlib "$RLIB" --scratch "$EMPTY_SSD_DIR" \
  --clang "$(command -v clang)" --rustc "$(command -v rustc)" --node "$NODE"
```

## Interpreter release order

Use the same trace command with `--sized` to include the interpreter.
The [fixture](ownership/sized.spx) gives left, right and trailing buffers
distinct lengths of 4017, 4329 and 4665 bytes. It returns 82 like the small
example. The [standalone observer](ownership/observe.rs) calibrates three
allocation sizes with the same Rust toolchain, then records matching
allocations and deallocations during one checked interpreter invocation.
It checks each address against its allocation, counts every release and
reports the corresponding field label. It never reads payloads or prints
addresses. This is a fixture-specific check. Other allocations in those
size classes could invalidate the observation.

With development compiler `d648c6e9879e` the interpreter released 7, 5, 1
on all four paths. Only normal return matched the table above. In the
[macOS arm64 rerun](ownership-sized-macos.json) with compiler
`73425dce98c4`, all four columns including the interpreter followed the
orders shown above. Both the original move and a transfer of the entire
left subtree returned 82 on success and selected arithmetic status 1 on
failure. The subtree cases also permute field IDs so sorting cannot
produce the required order. The small native and Wasm probes passed again.

The [graph tests](../../tests/cleanup_backends/shared_loan_source.rs)
check the intact and overflow programs before and after canonical
formatting, including three distinct array roots, exact range bounds,
status sources and cleanup paths. They reject changed wire data, stale
input, forged loans and reversed cleanup actions.

## Failure with a live local

Add `--sized --local` to the trace command. The driver inserts a local
copy of 4791 bytes with label 9 in both `settle` and `discard`. The
observer can now distinguish that allocation from all three parameter
leaves. The copy uses a range of a larger array to keep their allocation
sizes distinct. A 13-byte zeroed local first exposed the defect. With
compiler `73425dce98c4` the interpreter released the parameter leaves in
order 7, 5, 1 after the failed call. The same small control now gives
7, 1, 5 and retains arithmetic status 1.

The [four-buffer trace](ownership-local-macos.json) with development
compiler `298a5e3e3f99` records these orders for the interpreter,
Clang at both optimization levels and Node Wasm on macOS arm64. Moving
the entire left subtree gives the same labels.

| Path | Release order | Outcome |
| --- | --- | --- |
| Early return | 7, 9, 1, 5 | 7 |
| Normal return | 7, 5, 9, 1 | 75 |
| Whole discard | 9, 1, 5, 7 | 0 |
| Overflow in the first callee | 7, 9, 1, 5 | Arithmetic status 1 |

The main result is the sum of the three successful calls, 82. The
failure run stops at the first call. The ordinary local must still be
live when its block's plan runs. This check covers root blocks without
postconditions. Nested block locals and staged temporaries are untested.

## Limits

- The graph gives planned cleanup order. The original workload checks
  results and bounds on live Wasm entries. The separate trace above
  observes individual native and Wasm releases. The sized observer covers
  ordinary parameter leaves and the separate local mode covers one
  additional root-block buffer (#4162).
- The fixtures use `Bytes` because reading a `string` field copies it and
  native and Wasm builds refuse `resource` values.
- Variants, generic collections, loops, reinitialization and cross-package
  calls are outside this workload. An application that needed manual
  ownership plumbing is still missing. These parts of #3986 remain open.
