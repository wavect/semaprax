"""Time fresh invocations under the same macOS sandbox, one process at a time."""

import argparse
import json
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import probe  # noqa: E402
import pattern_probe  # noqa: E402
from measure_runtime import m, variants, inputs  # noqa: E402


def staged(work):
    # The profile permits reads from WORK. Copy only fixed public inputs.
    dest = work / "scripts/json_schema"
    dest.mkdir(parents=True)
    for file in m.SC.iterdir():
        if file.suffix in {".spx", ".py", ".c"} and not file.name.startswith("test_"):
            shutil.copyfile(file, dest / file.name)
    exact = work / "examples/json-integer/src/exact.spx"
    exact.parent.mkdir(parents=True)
    shutil.copyfile(m.SC.parents[1] / "examples/json-integer/src/exact.spx", exact)
    return dest / "validate_batch.py"


def checked(cmd, work, payload):
    start = time.monotonic()
    run = subprocess.run(
        cmd,
        cwd=work,
        input=payload,
        capture_output=True,
        timeout=120,
        env={
            "HOME": str(work),
            "TMPDIR": str(work),
            "PATH": "/usr/bin:/bin",
            "LC_ALL": "C",
        },
    )
    elapsed = time.monotonic() - start
    assert run.returncode == 0 and not run.stderr, run.stderr[:500]
    return elapsed, run.stdout


def sample(a, group, repeat, cases, expected):
    request, payload, ready, _ = inputs(cases, a.engine_pin)
    options = ["--session", "--prepared"] if repeat == 128 else []
    driver = {
        "variants": "variants_probe.py",
        "patterns": "pattern_probe.py",
        "primary": "probe.py",
    }[group]
    timings = {"semaprax": [], "default": [], "strict-bytecode": []}
    outputs = {}
    for _ in range(3):
        with tempfile.TemporaryDirectory(dir=a.scratch) as root:
            work = Path(root)
            script = staged(work)
            cmd = [
                "/usr/bin/sandbox-exec",
                "-D",
                f"BINARY={a.engine}",
                "-D",
                f"WORK={work}",
                "-f",
                probe.SANDBOX,
                Path(sys.executable).resolve(),
                "-I",
                "-B",
                script,
                "--engine",
                a.engine,
                "--engine-pin",
                a.engine_pin,
                "--scratch",
                work,
                *options,
            ]
            elapsed, out = checked(cmd, work, payload if options else request)
            timings["semaprax"].append(elapsed)
            if options:
                assert out.startswith(ready)
                frames = list(map(json.loads, out[len(ready) :].splitlines()))
                assert len(frames) == repeat
                for frame in frames:
                    assert list(map(m.observation, frame)) == expected
            else:
                assert (
                    list(map(m.observation, map(json.loads, out.splitlines())))
                    == expected
                )
            assert outputs.setdefault("semaprax", m.digest(out)) == m.digest(out)
        for key in ("default", "strict-bytecode"):
            cmd = [
                sys.executable,
                "-I",
                "-B",
                HERE / driver,
                "--ailang",
                a.ailang,
                "--module",
                a.module,
                "--scratch",
                a.scratch,
                "--repeat",
                str(repeat),
            ]
            if key == "strict-bytecode":
                cmd.append("--strict-bytecode")
            result = json.loads(subprocess.check_output(cmd, timeout=140))
            assert result["success"] and result["mode"] == key
            assert (
                result["observation_count"] == len(cases) * repeat
                and result["refusal"] == "refused"
            )
            assert (
                outputs.setdefault(key, "sha256:" + result["stdout_sha256"])
                == "sha256:" + result["stdout_sha256"]
            )
            timings[key].append(result["elapsed_seconds"])
    return dict(
        documents=len(cases) * repeat,
        expected=expected,
        output=outputs,
        samples=timings,
        medians={k: statistics.median(v) for k, v in timings.items()},
    )


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("assertions required")
    p = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("scratch", "ailang", "module", "engine"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--engine-pin", required=True)
    args = p.parse_args()
    evidence = dict(
        channel="macOS sandbox-exec",
        engine=args.engine_pin,
        ailang=probe.BINARY,
        module=probe.MODULE,
        profile=probe.digest(probe.SANDBOX),
        primary=sample(args, "primary", 1, m.CASES, m.EXPECTED),
        repeated=sample(args, "primary", 128, m.CASES, m.EXPECTED),
        variants=sample(args, "variants", 1, variants.CASES, variants.EXPECTED),
        patterns=sample(
            args, "patterns", 1, pattern_probe.CASES, pattern_probe.EXPECTED
        ),
    )
    print(json.dumps(evidence, sort_keys=True, indent=2))
