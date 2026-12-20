"""Run paired AILANG and hosted SEMAPRAX semantic operation budgets."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "scripts/surface_audit"))
import audit  # noqa: E402

spec = importlib.util.spec_from_file_location(
    "ailang_budgets_compare", HERE.parent / "budgets/compare.py"
)
budgets = importlib.util.module_from_spec(spec)
spec.loader.exec_module(budgets)


def spx_source(name):
    audit.require(name in budgets.CASES, "unknown case")
    count = budgets.CASES[name][1]
    helper = (
        """@id("demo.helper")
fn helper(view: borrow Slice<u8>) -> usize uses { process.stdout.write } {
    stdout_append(view)
}
"""
        if name == "usercall"
        else ""
    )
    operation = "helper(view)" if name == "usercall" else "stdout_append(view)"
    calls = "".join(f"    let write{i} = {operation};\n" for i in range(count))
    condition = " && ".join(f"write{i} == 2usize" for i in range(count))
    return (
        """module test.hosted_budget;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
"""
        + helper
        + """@id("demo.run")
fn run() -> bool uses { process.stdin.read, process.stdout.write } {
    let owned = stdin_read();
    let input = bytes_as_slice(owned);
    let view = byte_range(input, 0usize, byte_len(input));
"""
        + calls
        + f"    {condition}\n"
        + """}
@id("main") fn main() -> i64 { 0 }
"""
    ).encode()


def expected(name):
    audit.require(name in budgets.CASES, "unknown case")
    count = budgets.CASES[name][1]
    observed = 0 if name == "zero" else 1 if name == "over" else count
    fail = None
    if name in ("zero", "over"):
        limit = 0 if name == "zero" else 1
        fail = {
            "kind": "maximum",
            "scope": "invocation",
            "effect": "stdout_write",
            "used": observed,
            "limit": limit,
        }
    elif name == "under":
        fail = {
            "kind": "minimum",
            "scope": "invocation",
            "effect": "stdout_write",
            "used": 1,
            "limit": 2,
        }
    minimum = 1 if name in ("atmin", "both") else 2 if name == "under" else 0
    maximum = (
        1
        if name in ("exact", "over", "both")
        else 0
        if name == "zero"
        else 2
        if name == "two"
        else None
    )
    invocation = {"minimum": minimum, "maximum": maximum}
    helper = {"minimum": 1, "maximum": None} if name == "usercall" else None
    events = [{"effect": "stdin_read", "used": 1, "denied": False}]
    events.extend(
        {"effect": "stdout_write", "used": i, "denied": False}
        for i in range(1, observed + 1)
    )
    if name in ("zero", "over"):
        events.append({"effect": "stdout_write", "used": observed, "denied": True})
    return {
        "schema": "semaprax.hosted-budget-comparison-driver.v1",
        "case": name,
        "entry": "demo.run",
        "completed": fail is None,
        "outcome": "budget_failure" if fail else "returned_true",
        "policy": {"invocation": invocation, "helper": helper},
        "used": [0, 1, observed, 0],
        "failure": fail,
        "stdout_hex": ("410a" * count) if fail is None else "",
        "stderr_hex": "",
        "events": events,
        "dropped": 0,
        "truncated": False,
    }


def same_shape(actual, expected_value):
    if type(actual) is not type(expected_value):
        return False
    if type(actual) is dict:
        return actual.keys() == expected_value.keys() and all(
            same_shape(actual[k], expected_value[k]) for k in actual
        )
    if type(actual) is list:
        return len(actual) == len(expected_value) and all(
            same_shape(a, b) for a, b in zip(actual, expected_value)
        )
    return actual == expected_value


def validate_driver(name, status, stdout, stderr):
    audit.require(
        type(status) is int and status == 0 and not stderr and stdout.endswith(b"\n"),
        "hosted driver process failure",
    )
    actual = audit.parse(stdout)
    audit.require(
        same_shape(actual, expected(name)), "hosted outcome or evidence mismatch"
    )
    return actual


def compare(compiler, ailang, driver, scratch):
    paths = (compiler, ailang, driver, scratch)
    audit.require(
        all(path.is_absolute() for path in paths)
        and scratch.is_dir()
        and all(path.is_file() for path in paths[:3]),
        "absolute executables and scratch required",
    )
    scripts = {
        "comparison": Path(__file__).resolve(),
        "driver_source": HERE / "driver.rs",
        "ailang_cases": Path(budgets.__file__).resolve(),
        "surface_audit": Path(audit.__file__).resolve(),
    }
    tools = {"compiler": compiler, "ailang": ailang, "driver": driver, **scripts}
    before = {name: audit.file_digest(path) for name, path in tools.items()}
    rows, snapshots = [], []
    with tempfile.TemporaryDirectory(
        prefix="ailang-hosted-budget-", dir=scratch
    ) as root:
        work = Path(root)
        home = work / "home"
        home.mkdir()
        env = {
            "LC_ALL": "C",
            "PATH": os.environ.get("PATH", os.defpath),
            "HOME": str(home),
            "TMPDIR": str(work),
            "GOMAXPROCS": "1",
            "GOMEMLIMIT": "384MiB",
        }
        version_code, version, version_error = audit.run(
            [ailang, "--version"], work, env
        )
        audit.require(
            version_code == 0
            and not version_error
            and version.startswith(b"AILANG v1.1.0\n"),
            "AILANG version",
        )
        for name in budgets.CASES:
            ailang_source = budgets.ailang_source(name)
            status, out, err = budgets.invoke_ailang(
                ailang, name, ailang_source, work, env
            )
            budgets.validate_ailang(name, status, out, err)
            snapshots.append((work / (name + ".ail"), ailang_source))
            source = spx_source(name)
            path, checked = audit.observe(compiler, work, env, "spx_" + name, source)
            audit.require(
                checked["exit"] == 0 and not checked["errors"],
                "SEMAPRAX source rejected",
            )
            code, driver_out, driver_err = audit.run(
                [driver, "--case", name, "--source", path], work, env
            )
            observation = validate_driver(name, code, driver_out, driver_err)
            audit.require(path.read_bytes() == source, "SEMAPRAX source drift")
            snapshots.append((path, source))
            rows.append(
                {
                    "case": name,
                    "ailang": {
                        "source_sha256": audit.digest(ailang_source),
                        "exit": status,
                        "stdout_hex": out.hex(),
                        "stdout_sha256": audit.digest(out),
                        "stderr_sha256": audit.digest(err),
                        "budget_diagnostic": budgets.CASES[name][4],
                    },
                    "semaprax": {
                        "source_sha256": audit.digest(source),
                        "compiler_check_sha256": checked["check_sha256"],
                        "driver_stdout_sha256": audit.digest(driver_out),
                        "observation": observation,
                    },
                }
            )
        audit.require(
            all(path.read_bytes() == data for path, data in snapshots), "source drift"
        )
        audit.require(
            before == {name: audit.file_digest(path) for name, path in tools.items()},
            "tool drift",
        )
    return {
        "schema": "semaprax.ailang-hosted-budget-comparison.v1",
        "authority": "none",
        "tools": before,
        "ailang_version_sha256": audit.digest(version),
        "cases": rows,
        "limitations": [
            "caller_trusts_driver_library_binding",
            "hosted_interpreter_only",
            "different_runtime_publication_semantics",
            "not_a_cross_backend_claim",
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in ("compiler", "ailang", "driver", "scratch"):
        parser.add_argument("--" + flag, type=Path, required=True)
    args = parser.parse_args()
    try:
        result = compare(args.compiler, args.ailang, args.driver, args.scratch)
        sys.stdout.write(
            json.dumps(
                result, sort_keys=True, separators=(",", ":"), ensure_ascii=False
            )
            + "\n"
        )
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        UnicodeError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"hosted comparison refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
