"""Replay identical fixed signed cases through matched identity fixtures."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(ROOT / "scripts/graph_review"))
import run as property_run  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

INPUTS = (-1000, -101, -1, 0, 1, 99, 100, 101, 102, 1000, 9223372036854775807)
PROPERTY = b"""    @property(iterations: 16, seed: 42, int_min: 0, int_max: 1000)
    test "identity" {
        forall x: Int {
            assert_eq(identity(x), x)
        }
    }
}
"""


def require(value, message):
    if not value:
        raise ValueError(message)


def scalar(value):
    require(
        type(value) is int and -(2**63) < value <= 2**63 - 1,
        "input outside fixed profile",
    )
    return str(value) if value >= 0 else f"(0 - {abs(value)})"


def kodo_program(source, inputs=INPUTS):
    require(
        source.count(PROPERTY) == 1 and source.endswith(PROPERTY),
        "unexpected original Kodo property fixture",
    )
    require(tuple(inputs) == INPUTS, "unrecognized input inventory")
    rows = []
    for i, value in enumerate(inputs):
        literal = scalar(value)
        rows.append(
            f'    test "case_{i:02}" {{ assert_eq(identity({literal}), {literal}) }}\n'
        )
    return source[: -len(PROPERTY)] + "".join(rows).encode() + b"}\n"


def expected_failure(variant, value):
    require(
        variant in ("valid", "broken") and type(value) is int and value in INPUTS,
        "invalid oracle input",
    )
    return variant == "broken" and value > 100


def kodo_rows(result, variant, inputs=INPUTS):
    require(tuple(inputs) == INPUTS and result.returncode == 0, "Kodo runner refusal")
    output = bytearray()
    errors = bytearray()
    rows = []
    for i, value in enumerate(inputs):
        failed = expected_failure(variant, value)
        output.extend(f"test case_{i:02} ... {'FAILED' if failed else 'ok'}\n".encode())
        actual = value - 1 if failed else value
        if failed:
            errors.extend(
                f"assertion failed: assert_eq\n  left:  {actual}\n  right: {value}\n".encode()
            )
        rows.append(
            dict(
                input=str(value),
                oracle=str(value),
                actual=str(actual),
                outcome="postcondition_failed" if failed else "returned",
            )
        )
    failed = sum(expected_failure(variant, value) for value in inputs)
    output.extend(
        f"\ntest result: {'FAILED' if failed else 'ok'}. {len(inputs) - failed} passed; {failed} failed; 0 skipped; 0 todo; {len(inputs)} total\n".encode()
    )
    require(
        result.stdout == bytes(output) and result.stderr == bytes(errors),
        "Kodo incomplete or incorrect lifecycle",
    )
    return rows


def spx_row(variant, value, result):
    outcome = result["outcome"]
    if expected_failure(variant, value):
        require(
            review.encode(outcome) == review.encode(regression.POST),
            "expected checked postcondition failure",
        )
        return dict(
            input=str(value),
            oracle=str(value),
            outcome="postcondition_failed",
            actual=None,
            interpreter=result["interpreter"],
        )
    require(
        outcome.get("kind") == "returned"
        and outcome.get("type") == "i64"
        and outcome.get("value") == str(value),
        "wrong checked return",
    )
    return dict(
        input=str(value),
        oracle=str(value),
        outcome="returned",
        actual=outcome["value"],
        interpreter=result["interpreter"],
    )


def empty_control(result):
    require(
        result.returncode == 0 and not result.stderr, "Kodo empty-selection refusal"
    )
    doc = json.loads(result.stdout)
    require(
        doc
        == {
            "event": "summary",
            "total": 0,
            "passed": 0,
            "failed": 0,
            "skipped": 0,
            "todo": 0,
        }
        and all(
            type(doc[k]) is int
            for k in ("total", "passed", "failed", "skipped", "todo")
        ),
        "invalid Kodo empty selection",
    )
    return doc


def run(compiler, kodoc, runtime, z3, scratch):
    artifacts = {
        "compiler": compiler,
        "kodoc": kodoc,
        "runtime": runtime,
        "z3_library": z3,
        "driver": Path(__file__).resolve(),
        "kodo_environment": HERE / "run.py",
        "regression": Path(regression.__file__).resolve(),
        "review": Path(review.__file__).resolve(),
    }
    require(
        all(p.is_absolute() and p.is_file() for p in artifacts.values()),
        "absolute artifact paths required",
    )
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    identities = {k: property_run.file_digest(p) for k, p in artifacts.items()}
    files = {
        f"{name}{suffix}": (HERE / f"{name}{suffix}").read_bytes()
        for name in ("valid", "broken")
        for suffix in (".ko", ".spx")
    }
    input_wire = review.encode(list(INPUTS))
    cases = []
    with tempfile.TemporaryDirectory(prefix="shared-properties-", dir=scratch) as name:
        work = Path(name)
        env = property_run.process_env(work, runtime, z3)

        def invoke(argv):
            with (
                tempfile.TemporaryFile(dir=work) as out,
                tempfile.TemporaryFile(dir=work) as err,
            ):
                proc = subprocess.run(
                    argv,
                    cwd=work,
                    env=env,
                    stdin=subprocess.DEVNULL,
                    stdout=out,
                    stderr=err,
                    timeout=120,
                )
                out.seek(0)
                err.seek(0)
                stdout, stderr = out.read(1048577), err.read(65537)
            require(
                len(stdout) <= 1048576 and len(stderr) <= 65536, "process output bound"
            )
            return subprocess.CompletedProcess(argv, proc.returncode, stdout, stderr)

        for variant in ("valid", "broken"):
            source_kodo = files[variant + ".ko"]
            source_spx = files[variant + ".spx"]
            generated = kodo_program(source_kodo)
            (work / "case.ko").write_bytes(generated)
            (work / "probe.spx").write_bytes(source_spx)
            kproc = invoke([str(kodoc), "test", "case.ko"])
            krows = kodo_rows(kproc, variant)
            info, node = regression.checked(
                compiler, source_spx, "probe.identity", identities["compiler"]
            )
            require(
                node["params"]
                and len(node["params"]) == 1
                and node["params"][0]["type_id"] == "i64"
                and node["return_type_id"] == "i64"
                and len(node["ensures_graph"]) == 1,
                "unexpected checked fixture interface",
            )
            srows = []
            for value in INPUTS:
                result = regression.evaluate(
                    compiler, work, source_spx, info, node, [str(value)]
                )
                srows.append(spx_row(variant, value, result))
                require(
                    (work / "probe.spx").read_bytes() == source_spx, "SPX source drift"
                )
            require(
                [row["outcome"] for row in krows] == [row["outcome"] for row in srows],
                "cross-language per-case outcome mismatch",
            )
            require((work / "case.ko").read_bytes() == generated, "Kodo fixture drift")
            cases.append(
                dict(
                    variant=variant,
                    kodo_source=review.digest(source_kodo),
                    spx_source=review.digest(source_spx),
                    generated_kodo=review.digest(generated),
                    checked_graph=info["graph"],
                    kodo_exit=kproc.returncode,
                    kodo_stdout=review.digest(kproc.stdout),
                    kodo_stderr=review.digest(kproc.stderr),
                    kodo=krows,
                    semaprax=srows,
                )
            )
        empty = invoke(
            [str(kodoc), "test", "case.ko", "--filter", "__no_such_case__", "--json"]
        )
        empty_doc = empty_control(empty)
        missing = invoke(
            [str(compiler), "interpret", "probe.spx", "--function", "no-such-function"]
        )
        require(
            missing.returncode == 1
            and not missing.stdout
            and b"SPX-F102" in missing.stderr,
            "SPX missing-function refusal mismatch",
        )
        require(
            (work / "probe.spx").read_bytes() == files["broken.spx"]
            and (work / "case.ko").read_bytes() == kodo_program(files["broken.ko"]),
            "fixture changed",
        )
    require(
        {k: property_run.file_digest(p) for k, p in artifacts.items()} == identities
        and {k: (HERE / k).read_bytes() for k in files} == files,
        "tool or fixture drift",
    )
    report = dict(
        schema="semaprax.kodo-shared-property-inputs.v1",
        authority="none",
        tools=identities,
        inputs=[str(v) for v in INPUTS],
        inputs_sha256=review.digest(input_wire),
        cases=cases,
        controls=dict(
            kodo_empty=dict(
                exit=empty.returncode,
                summary=empty_doc,
                stdout=review.digest(empty.stdout),
                stderr=review.digest(empty.stderr),
            ),
            spx_missing=dict(
                exit=missing.returncode,
                diagnostic="SPX-F102",
                stdout=review.digest(missing.stdout),
                stderr=review.digest(missing.stderr),
            ),
        ),
        nonclaims=[
            "finite_ordered_inputs_only",
            "no_generator_equivalence",
            "no_runtime_value_on_spx_failure",
        ],
    )
    wire = review.encode(report)
    require(len(wire) <= review.MAX_REPORT, "report exceeds bound")
    return wire


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "kodoc", "runtime", "z3-library", "scratch"):
        p.add_argument("--" + key, type=Path, required=True)
    a = p.parse_args()
    try:
        sys.stdout.buffer.write(
            run(a.compiler, a.kodoc, a.runtime, a.z3_library, a.scratch)
        )
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"shared property replay refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
