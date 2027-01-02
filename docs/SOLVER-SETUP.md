# Set up the contract solver from a release

Status: offline solver setup instructions.

Audience: users of contract verification.

`semaprax verify --contracts` needs a Python environment that contains
`z3-solver==5.5.0.0`. The compiler can create one from a wheel you have
already downloaded. It can also explain why an environment does not work.
Neither command needs a source checkout, pip or network access.

## Before you start

| Requirement | Value |
| --- | --- |
| Installation platform | macOS on arm64 |
| Python for installation | CPython 3.13, selected by absolute path |
| Solver package | `z3-solver==5.5.0.0` wheel tagged `py3-none-macosx_*_arm64` for your macOS version or older |
| Wheel digest | SHA-256 from a source you trust |
| Destination | New directory on a volume that supports symbolic links |

The `z3_solver-5.5.0.0-py3-none-macosx_13_0_arm64.whl` digest listed by
[PyPI](https://pypi.org/pypi/z3-solver/5.5.0.0/json) is
`e891d3a0e31f5899d3beed8345b4565787cb59d9e2bb205ec86a776674096e89`.
Confirm the digest with a source you trust. On macOS arm64 with CPython
3.13.13, an initial development binary installed this wheel in 1.39 seconds
(93,770,071 bytes) and verified the first proof in 0.39 seconds. All eight
[setup checks](../scripts/test-solver-setup.py) passed, including refutation
and drift. The [published v0.15.0 route](SOLVER-RELEASE-015.md) passed separately.

## Install and check

Set `WHEEL`, `WHEEL_SHA256` and `PYTHON` yourself. `SOLVER` must not exist,
and its parent directory must be private to you.

```sh
semaprax verify --install-solver "$WHEEL" --sha256 "$WHEEL_SHA256" --python "$PYTHON" --out "$SOLVER"
semaprax verify --check-solver "$SOLVER/bin/python"
semaprax verify --contracts pick.spx --solver "$SOLVER/bin/python" --scratch "$TMPDIR"
```

The installer checks the digest before it opens the archive. It then checks
the version, platform tag, paths and every `RECORD` hash before it creates
the destination. It omits the wheel's `z3` command line tool. Finally it
loads the bundled library and runs one small query. If installation fails,
is killed, or reaches its deadline, inspect and remove the unfinished
directory before you retry. It is not automatically deleted.

The environment links to the Python you selected. Keep that Python in place
and do not move the environment. To uninstall, delete the directory.

## Read the result

Both commands print one `semaprax.solver-setup.v1` JSON object. Exit 0 means
`status` is `ready`. Exit 2 means `refused`, with a stable `code`, a `detail`
and a `next_action`. Scripts and CI should test the exit status and `code`.
Malformed command lines also exit 2 and print usage to stderr without JSON.

| Code | Meaning |
| --- | --- |
| `platform_unsupported`, `python_unsupported` | This host or Python is outside the supported set |
| `digest_invalid`, `digest_mismatch` | The pin is malformed or the wheel differs from it |
| `wheel_unavailable`, `wheel_invalid`, `wheel_incompatible` | The wheel cannot be read, is malformed or is for another version or platform |
| `target_unavailable`, `install_failed` | The destination exists or could not be completed |
| `python_missing`, `python_failed`, `timeout` | The selected Python is absent, returned no valid report or ran too long |
| `package_missing`, `version_mismatch`, `package_changed` | The solver is absent, has another version or differs from its `RECORD` |
| `library_unavailable` | The bundled Z3 library did not load or answer |

`--check-solver` also accepts an environment you created yourself on another
platform, with CPython 3.11 or newer. A ready result there is a local
observation and does not extend the supported installation platforms.

`proof_coverage` is always `not_assessed`. A ready solver does not mean that
a contract is supported or proved. `verify --contracts` reports that
[separately](../scripts/graph_review/VERIFY-CONTRACTS.md#use-the-compiler-command).

## Limits and trust

- A wheel may have at most 128 MiB, 512 members and 512 MiB expanded.
  Installation has a 120 second deadline and the check has 60 seconds.
- You trust the selected Python, the origin of the digest and the wheel's
  native code. All of them run with your operating system privileges. The
  digest pins bytes and does not make them safe.
- The commands contain no download code. They do not sandbox Python or Z3,
  so use an operating system control if you must enforce network isolation.
- `--check-solver` loads code from the environment you select. Its `RECORD`
  and receipt are local files. They reveal accidental changes but cannot
  detect someone who rewrites both the package and its metadata.
- Installation on Linux, Windows and Intel Macs is refused. The VS Code
  extension does not run this diagnostic yet.

## Test it

The refusal tests run without a compiler or wheel. The variables below add
the command tests and a real installation that proves a program, refutes a
changed body, rejects a stale receipt and detects a modified package. The
run prints installation time, installed size and verification time.

```sh
SPX="$SPX" PYTHON="$PYTHON" WHEEL="$WHEEL" WHEEL_SHA256="$WHEEL_SHA256" \
  "$PYTHON" -IB scripts/test-solver-setup.py -v
```

Use a `semaprax` binary from an unpacked release as `SPX`. Record its
version, the wheel digest and the printed costs here after that run.
