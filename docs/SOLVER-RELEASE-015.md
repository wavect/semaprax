# Verify contracts offline with v0.15.0

Status: instructions for the published v0.15.0 source release.

Audience: users verifying contracts with the v0.15.0 release.

The published v0.15.0 compiler has no `verify --contracts`,
`--install-solver` or `--check-solver` command. You can still verify
contracts with the Python tools in the v0.15.0 source release and the
standalone [solver installer](../scripts/solver_setup.py). You do not need a
Git checkout, pip or a network connection once you have the files below.

For compilers that include these commands, use [solver setup](SOLVER-SETUP.md).

## Collect the files

| Variable | Absolute path or value |
| --- | --- |
| `SPX` | v0.15.0 macOS arm64 compiler |
| `SOLVER_TOOLS` | `scripts/graph_review` in the unpacked v0.15.0 source release |
| `SETUP` | Copy of `scripts/solver_setup.py` from a revision you reviewed |
| `PYTHON` | CPython 3.13 for arm64 |
| `WHEEL` | `z3-solver==5.5.0.0` wheel for macOS arm64 |
| `WHEEL_SHA256` | Wheel digest from a source you trust |
| `WORK` | New private directory on a volume that supports symbolic links |

The source release corresponds to commit
`726fefa0e8176ba31aa989a1a31e65b341568bb3`. It does not contain
`solver_setup.py`, which was added later. Keep all the release's Python files
together because the verifier imports its neighbours.

The compiler's SHA-256 must be
`80e32e311fda463f54b558dc3498d12a30eb2081d4eace413727276ab737936a`.
[Solver setup](SOLVER-SETUP.md#before-you-start) lists the wheel digest.

```sh
shasum -a 256 "$SPX" "$WHEEL" "$SETUP"
```

Compare the output before you continue.

## Install and verify

Run each command separately and stop if one fails. The standalone installer
takes `install` and `check`, not the compiler's `--install-solver` flags.

```sh
mkdir -m 700 "$WORK" "$WORK/scratch"
"$PYTHON" -I -B "$SETUP" install "$WHEEL" "$WHEEL_SHA256" "$WORK/solver"
"$WORK/solver/bin/python" -I -B "$SETUP" check
cp "$SOLVER_TOOLS/variant-contract.spx" "$WORK/choice.spx"
```

```sh
set -- --compiler "$SPX" --scratch "$WORK/scratch" --source "$WORK/choice.spx"
"$WORK/solver/bin/python" -I -B "$SOLVER_TOOLS/verify_contracts.py" "$@" > "$WORK/choice.json"
"$WORK/solver/bin/python" -I -B "$SOLVER_TOOLS/verify_contracts.py" "$@" \
  --verify "$WORK/choice.json" --compact --max-bytes 2048
```

Both verification commands should exit 0. To see a refutation, replace
`if n < 0 => n` with `if n < 0 => 0` in `choice.spx`. Checking the old receipt
should now exit 2. A fresh check should exit 3 and report a negative input
with a replayed postcondition failure for `choice.step`.

To uninstall, delete `WORK`.

## Read the result

| Exit | Installer | Verifier |
| --- | --- | --- |
| 0 | Solver is ready | Every checked function is proved |
| 2 | Refused, with `code` and `next_action` in JSON | Input or receipt refused |
| 3 | Not used | A contract is refuted |

Treat any other verifier exit as no proof. A ready solver says nothing about
coverage, so the installer always reports `proof_coverage` as `not_assessed`.
If verification fails without a report, run `check` first. The
[code table](SOLVER-SETUP.md#read-the-result) explains each refusal.

## Run the regression

Use the [release test](../scripts/test-solver-release.py) with its neighbour
`solver_setup.py`. It skips unless `SOLVER_TOOLS` is set, then requires every
input and the exact compiler digest above.

```sh
SPX="$SPX" SOLVER_TOOLS="$SOLVER_TOOLS" PYTHON="$PYTHON" WHEEL="$WHEEL" WHEEL_SHA256="$WHEEL_SHA256" \
  SOLVER_TEST_TMPDIR="$SOLVER_TEST_TMPDIR" \
  "$PYTHON" -I -B scripts/test-solver-release.py -v
```

The test copies the tools to a temporary directory and runs every release
command with macOS `sandbox-exec` denying network access. Set
`SOLVER_TEST_TMPDIR` to an existing private directory on the external volume.
The test first checks that the sandbox denies a loopback connection; it does
not create a listener or attempt an outbound connection. It then covers:

- installation, proof, compact receipt replay and a replayed counterexample
- a stale receipt, a wrong wheel digest and a changed solver package
- a missing solver and a mismatched package version
- a valid program with an effect that the verifier does not support

## Local release results

On macOS 26.5.1 arm64, CPython 3.13.13 installed the pinned wheel in
1.10 seconds (93,770,101 bytes). Verification took 0.26 seconds on the
repeat run. The first run before the deadline case took 1.20 seconds for
installation and 1.12 seconds for verification. Both used the published
binary from [v0.15.0](https://github.com/wavect/semaprax/releases/tag/v0.15.0)
and the [verifier from the matching source](https://github.com/wavect/semaprax/tree/726fefa0e8176ba31aa989a1a31e65b341568bb3/scripts/graph_review).
The sandbox refused the network probe. The repeated run also stopped a
verification with a 1 ms host budget before proving the original program.

| File | SHA-256 |
| --- | --- |
| macOS arm64 archive | `f0ee1e107e3eca786f2184841eede59c193af802502ae0a4dd2a30f54f8bc5d9` |
| Released verifier | `92b568a3ccba90c47007c05787322b010a1ed8f5e6494db2fa7774d96e9c8300` |
| Example | `f9cde765174c901c3922828534b17af5997360afd3184c0cf2b92de7f7e69c66` |
| Standalone installer from this branch | `e0393da824e38bc6987127f7b1c5ed30ee1f9d431f55e1f4952b39cf96c33567` |

The verifier sets a 1,000 ms solver budget per query. A host timeout
discards the report. CLI clients, editors and CI must treat that outcome
as unavailable, even if part of the output is readable. The solver setup
JSON field `proof_coverage` stays `not_assessed` even after a successful
installation. Only the verifier can report a proof.

## Limits and trust

- This route covers v0.15.0 on macOS arm64 with CPython 3.13 only. It makes
  no claim about Linux, Windows or Intel Macs.
- The installer has a 120 second deadline when the compiler runs it. The
  standalone route limits only its final solver check, to 60 seconds. Apply
  your own deadline to installation and verification. The regression stops a
  command after 180 seconds but does not exercise a solver timeout.
- The version mismatch is simulated by editing package metadata. No other Z3
  version is installed.
- The commands contain no download code, but only the regression enforces
  network denial. Use an operating system control if you need that guarantee.
- You trust the compiler, both sets of Python tools, the selected Python and
  the wheel's native code. They run with your privileges. The test pins the
  compiler and wheel. It prints digests for `verify_contracts.py`, the example
  and the installer, but cannot confirm that `SOLVER_TOOLS` is the published
  source.
- There is no editor integration for v0.15.0.
