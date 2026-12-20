"""Run matched checked mutation and Kodo test suites with live tools."""

import argparse
import importlib.util
from pathlib import Path
import subprocess
import os
import signal
import time
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "scripts/graph_review"))
sys.path.insert(0, str(HERE))
import measure  # noqa: E402
import review  # noqa: E402

spec = importlib.util.spec_from_file_location(
    "property_comparison_run", HERE.parent / "property_comparison/run.py"
)
property_run = importlib.util.module_from_spec(spec)
spec.loader.exec_module(property_run)


def require(value, message):
    if not value:
        raise ValueError(message)


def stream(data):
    return {"bytes": len(data), "sha256": review.digest(data)}


def sources(suite, variant):
    require(
        suite in ("weak", "strong") and variant in ("baseline", "detected", "survivor"),
        "unknown fixture",
    )
    first = 11 if variant == "detected" else 10
    second = 21 if variant == "survivor" else 20
    kodo = f"""module mutation_demo {{
    meta {{ purpose: "matched mutation assertion suite", version: "1.0" }}
    fn choose(x: Int) -> Int {{
        if x == 0 {{ return {first} }}
        return {second}
    }}
    test "test.zero" {{ assert_eq(choose(0), 10) }}
"""
    if suite == "strong":
        kodo += '    test "test.other" { assert_eq(choose(1), 20) }\n'
    kodo += "}\n"
    spx = f"""module mutation_demo;

@id("demo.choose")
fn choose(x: i64) -> i64
{{
    if x == 0 {{ {first} }} else {{ {second} }}
}}

@id("test.zero")
fn zero() -> i64
    ensures result == 10
{{
    choose(0)
}}

"""
    if suite == "strong":
        spx += """@id("test.other")
fn other() -> i64
    ensures result == 20
{
    choose(1)
}

"""
    spx += """@id("app.main")
fn main() -> i64
{
    0
}
"""
    return kodo.encode("utf-8"), spx.encode("utf-8")


def expected(suite, variant):
    names = [
        ("test.zero", 11, 10) if variant == "detected" else ("test.zero", None, None)
    ]
    if suite == "strong":
        names.append(
            ("test.other", 21, 20)
            if variant == "survivor"
            else ("test.other", None, None)
        )
    return names


def invoke(argv, work, env):
    limit = 1048576
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        with subprocess.Popen(
            argv,
            cwd=work,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            start_new_session=True,
        ) as child:
            deadline = time.monotonic() + 120
            try:
                while child.poll() is None:
                    require(max(out.tell(), err.tell()) <= limit, "output limit")
                    require(time.monotonic() < deadline, "Kodo test timeout")
                    time.sleep(0.02)
            finally:
                if child.poll() is None:
                    try:
                        os.killpg(child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
            require(max(out.tell(), err.tell()) <= limit, "output limit")
            out.seek(0)
            err.seek(0)
            return subprocess.CompletedProcess(
                argv, child.returncode, out.read(limit), err.read(limit)
            )


def observe(result, expected_rows):
    """Check every named test, summary count, exit and assertion detail."""
    require(result.returncode == 0, "unexpected Kodo runner exit")
    require(
        expected_rows and len({row[0] for row in expected_rows}) == len(expected_rows),
        "invalid expected cases",
    )
    out = bytearray()
    err = bytearray()
    passed = 0
    rows = []
    for name, actual, wanted in expected_rows:
        failed = actual is not None
        label = "FAILED" if failed else "ok"
        out.extend(f"test {name} ... {label}\n".encode())
        if failed:
            err.extend(
                f"assertion failed: assert_eq\n  left:  {actual}\n  right: {wanted}\n".encode()
            )
        else:
            passed += 1
        rows.append(
            {
                "name": name,
                "outcome": "failed" if failed else "passed",
                "actual": actual,
                "expected": wanted,
            }
        )
    failed = len(rows) - passed
    verdict = "FAILED" if failed else "ok"
    out.extend(
        f"\ntest result: {verdict}. {passed} passed; {failed} failed; 0 skipped; 0 todo; {len(rows)} total\n".encode()
    )
    require(result.stdout == bytes(out), "Kodo selection, outcome or summary mismatch")
    require(result.stderr == bytes(err), "Kodo assertion output mismatch")
    return {
        "tests": rows,
        "total": len(rows),
        "passed": passed,
        "failed": failed,
        "skipped": 0,
        "todo": 0,
    }


def paired(compiler, kodoc, runtime, z3, work):
    require(
        work.is_absolute() and work.is_dir() and not any(work.iterdir()),
        "fresh work directory required",
    )
    artifacts = {
        "compiler": compiler,
        "kodoc": kodoc,
        "runtime": runtime,
        "z3_library": z3,
        "paired": HERE / "paired.py",
        "measure": HERE / "measure.py",
        "property_comparison": HERE.parent / "property_comparison/run.py",
    }
    for name in (
        "mutation",
        "review",
        "policy",
        "impact",
        "regression",
        "run_impacted",
        "clauses",
        "divisors",
    ):
        artifacts[name] = ROOT / "scripts/graph_review" / (name + ".py")
    require(
        all(path.is_absolute() and path.is_file() for path in artifacts.values()),
        "absolute artifact paths required",
    )
    identities = {
        name: property_run.file_digest(path) for name, path in artifacts.items()
    }
    fixtures = {}
    for suite in ("weak", "strong"):
        roots = HERE / (suite + "-roots.json")
        expected_roots = (
            b'["test.zero","test.other"]\n' if suite == "strong" else b'["test.zero"]\n'
        )
        require(roots.read_bytes() == expected_roots, "root inventory drift")
        fixtures[roots.name] = expected_roots
        for variant in ("baseline", "detected", "survivor"):
            _, spx = sources(suite, variant)
            path = HERE / (suite + "-" + variant + ".spx")
            require(path.read_bytes() == spx, "SPX fixture drift")
            fixtures[path.name] = spx
    spx_work = work / "spx"
    spx_work.mkdir()
    semaprax = measure.measure(compiler, spx_work)
    require(semaprax["compiler"] == identities["compiler"], "compiler identity drift")
    cases = []
    for suite in ("weak", "strong"):
        for variant in ("baseline", "detected", "survivor"):
            kodo, spx = sources(suite, variant)
            folder = work / (suite + "-" + variant)
            folder.mkdir()
            (folder / "case.ko").write_bytes(kodo)
            env = property_run.process_env(folder, runtime, z3)
            result = invoke([str(kodoc), "test", "case.ko"], folder, env)
            observation = observe(result, expected(suite, variant))
            require((folder / "case.ko").read_bytes() == kodo, "Kodo fixture drift")
            cases.append(
                {
                    "suite": suite,
                    "variant": variant,
                    "kodo_source": kodo.decode(),
                    "spx_source": spx.decode(),
                    "kodo_source_identity": stream(kodo),
                    "spx_source_identity": stream(spx),
                    "exit": result.returncode,
                    "stdout": stream(result.stdout),
                    "stderr": stream(result.stderr),
                    "observation": observation,
                }
            )
    require(
        all(
            (HERE / name).read_bytes() == content for name, content in fixtures.items()
        ),
        "fixture drift",
    )
    require(
        {name: property_run.file_digest(path) for name, path in artifacts.items()}
        == identities,
        "tool drift",
    )
    comparison = []
    for row in cases:
        suite, variant = row["suite"], row["variant"]
        outcome = (
            "baseline" if variant == "baseline" else semaprax[suite]["status"][variant]
        )
        observation = row["observation"]
        if variant == "baseline":
            require(observation["failed"] == 0, "Kodo baseline failed")
        else:
            require(
                (outcome == "detected_contract_failure") == (observation["failed"] > 0),
                "paired outcomes differ",
            )
        comparison.append(
            {
                "suite": suite,
                "variant": variant,
                "semaprax": outcome,
                "kodo_passed": observation["passed"],
                "kodo_failed": observation["failed"],
            }
        )
    return {
        "schema": "semaprax.kodo-mutation-pair.v1",
        "authority": "none",
        "tools": identities,
        "semaprax": semaprax,
        "kodo": cases,
        "comparisons": comparison,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("scratch", "compiler", "kodoc", "runtime", "z3-library"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch directory required",
        )
        with tempfile.TemporaryDirectory(
            prefix="mutation-pair-", dir=args.scratch
        ) as path:
            report = paired(
                args.compiler, args.kodoc, args.runtime, args.z3_library, Path(path)
            )
        sys.stdout.buffer.write(review.encode(report))
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"mutation pair refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
