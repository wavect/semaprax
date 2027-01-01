# Find a manifest name without the required prefix

Both validators return true for every input and promise that every name
starts with `pkg-`. Both accept lists of zero through eight UTF-8 strings.
An empty list satisfies the rule. A list containing one empty name breaks it.

| Local command | Result for the validator | Control | Exit | Wall time | JSON bytes |
| --- | --- | --- | ---: | ---: | ---: |
| [AILANG 1.10.0](manifest_names.ail) | `unknown`, reason `solver_unknown` | `control` verified | 1 | 0.10 s | 1,204 |
| [SEMAPRAX](manifest_names.spx) | `refuted`, interpreter replayed `[""]` at index 0 | constant `main` proved | 3 | 0.58 s | 719 |

AILANG accepted the source. Its verification JSON gave the overall outcome
`error`, one verified obligation and zero counterexamples. The validator
uses `std/list.all` with `startsWith`. This observation applies to that
form and release. [AILANG #2942](https://github.com/sunholo-data/ailang/issues/2942)
describes the application need. Other encodings may behave differently.

SEMAPRAX used the [literal-prefix and equality model](../../../scripts/graph_review/VERIFY-CONTRACTS.md#verify-a-list-of-utf-8-names)
with 18 representative strings. It proved length zero, then found a failing
input at length one. The checked interpreter reported `semaprax.contract.v1`,
code 2, in the first predicate. The [regression](../../../scripts/graph_review/test_text_list_contracts.py)
also checks a valid multibyte prefix contract and a later failing element.

## Reproduce the observation

Run each command from a private copy of this directory. Supply the trusted
Python environment and scratch directory described in the verifier guide.

```sh
ailang check manifest_names.ail
ailang verify --json --strict --int-model=int64 manifest_names.ail
semaprax verify --contracts manifest_names.spx --solver "$PYTHON" --scratch "$TMPDIR" --explain
```

One local invocation each on Apple M3 Pro, macOS 26.5.1. The released
[AILANG binary](https://github.com/sunholo-data/ailang/releases/tag/v1.10.0)
used Z3 4.12.5 in the network-denied environment with GOMAXPROCS=1. The
SEMAPRAX CLI was a local development build of this change with Python
`z3-solver==5.5.0.0`. Wall times include startup and, for SEMAPRAX, replay.
The separate AILANG source check took 0.30 s. The control functions, output
formats, tool builds and work completed differ. These single observations
cannot establish a speed or token ranking.
