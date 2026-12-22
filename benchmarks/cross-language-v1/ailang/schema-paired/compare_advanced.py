"""Compare fresh sandboxed processes over the advanced regex corpus."""

import argparse
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import advanced_probe as corpus  # noqa: E402
import compare_runtime as runtime  # noqa: E402
import measure as m  # noqa: E402
import probe  # noqa: E402
import re2_compiler  # noqa: E402
import replay_packet  # noqa: E402
import repeated_probe  # noqa: E402
from measure_runtime import inputs  # noqa: E402


def request_bytes():
    schemas = list(dict.fromkeys(schema for _, schema, _, _ in corpus.CASES))
    return m.encode(
        {
            "schemas": [m.b64(s) for s in schemas],
            "documents": [
                {"schema": schemas.index(schema), "document": m.b64(document)}
                for _, schema, document, _ in corpus.CASES
            ],
        }
    )


def repeated(args, cmd, work, compiler):
    request, frames, ready, _ = inputs(repeated_probe.CASES, args.engine_pin, compiler)
    samples = {
        mode: [] for mode in ("ordinary", "prepared", "default", "strict-bytecode")
    }
    outputs = {}
    reference = None
    for mode in ("ordinary", "prepared"):
        options = ["--session"]
        if mode == "prepared":
            options.append("--prepared")
        for _ in range(3):
            elapsed, out = runtime.checked(
                cmd + options, work, frames if mode == "prepared" else request * 128
            )
            samples[mode].append(elapsed)
            if mode == "prepared":
                assert out.startswith(ready)
                out = out[len(ready) :]
            replies = out.splitlines()
            assert len(replies) == 128
            for line in replies:
                assert (
                    list(map(m.observation, json.loads(line)))
                    == repeated_probe.EXPECTED
                )
            if reference is None:
                reference = out
            assert out == reference
            outputs[mode] = m.digest(out)
    for mode in ("default", "strict-bytecode"):
        command = [
            sys.executable,
            "-I",
            "-B",
            HERE / "repeated_probe.py",
            "--ailang",
            args.ailang,
            "--module",
            args.module,
            "--scratch",
            args.scratch,
            "--repeat",
            "128",
        ]
        if mode == "strict-bytecode":
            command.append("--strict-bytecode")
        for _ in range(3):
            answer = json.loads(subprocess.check_output(command, timeout=140))
            assert (
                answer["success"]
                and answer["mode"] == mode
                and answer["observation_count"] == 640
                and answer["refusal"] == "refused"
            )
            digest = "sha256:" + answer["stdout_sha256"]
            assert outputs.setdefault(mode, digest) == digest
            samples[mode].append(answer["elapsed_seconds"])
    setup, frame = frames.splitlines(keepends=True)[:2]
    return dict(
        documents=640,
        frames=128,
        expected=repeated_probe.EXPECTED,
        ordinary_frame=m.cost(request),
        prepared_frame=m.cost(frame),
        setup=m.cost(setup),
        ready=m.cost(ready),
        responses=outputs,
        samples=samples,
        medians={k: statistics.median(v) for k, v in samples.items()},
    )


def main():
    if not __debug__:
        raise SystemExit("assertions required")
    p = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("engine", "re2-compiler", "scratch", "ailang", "module"):
        p.add_argument("--" + name, type=Path, required=True)
    for name in ("engine-pin", "re2-pin"):
        p.add_argument("--" + name, required=True)
    a = p.parse_args()
    request = request_bytes()
    timings = {name: [] for name in ("semaprax", "default", "strict-bytecode")}
    digests = {}
    with tempfile.TemporaryDirectory(dir=a.scratch) as root:
        work = Path(root)
        script = runtime.staged(work)
        cmd = [
            "/usr/bin/sandbox-exec",
            "-D",
            f"BINARY={a.engine}",
            "-D",
            f"HELPER={a.re2_compiler}",
            "-D",
            f"WORK={work}",
            "-f",
            str(HERE / "re2.sb"),
            str(Path(sys.executable).resolve()),
            "-I",
            "-B",
            str(script),
            "--engine",
            str(a.engine),
            "--engine-pin",
            a.engine_pin,
            "--re2-compiler",
            str(a.re2_compiler),
            "--re2-pin",
            a.re2_pin,
            "--scratch",
            str(work),
        ]
        for _ in range(3):
            elapsed, raw = runtime.checked(cmd, work, request)
            assert (
                list(map(m.observation, map(json.loads, raw.splitlines())))
                == corpus.EXPECTED
            )
            digest = m.digest(raw)
            assert digests.setdefault("semaprax", digest) == digest
            timings["semaprax"].append(elapsed)
        _, packet = runtime.checked(cmd + ["--packet"], work, request)
        compiler = re2_compiler.Compiler(a.re2_compiler, a.re2_pin)
        expanded = replay_packet.expand(request, packet, a.engine_pin, compiler)
        assert expanded == raw
        for mode in ("default", "strict-bytecode"):
            for _ in range(3):
                command = [
                    sys.executable,
                    "-I",
                    "-B",
                    str(HERE / "advanced_probe.py"),
                    "--ailang",
                    str(a.ailang),
                    "--module",
                    str(a.module),
                    "--scratch",
                    str(a.scratch),
                ]
                if mode == "strict-bytecode":
                    command.append("--strict-bytecode")
                result = json.loads(subprocess.check_output(command, timeout=140))
                assert result["success"] and result["mode"] == mode
                assert (
                    result["observation_count"] == len(corpus.CASES)
                    and result["refusal"] == "refused"
                )
                digest = "sha256:" + result["stdout_sha256"]
                assert digests.setdefault(mode, digest) == digest
                timings[mode].append(result["elapsed_seconds"])
        print(
            json.dumps(
                {
                    "channel": "macOS sandbox-exec",
                    "repeated": repeated(a, cmd, work, compiler),
                    "engine": a.engine_pin,
                    "re2": a.re2_pin,
                    "ailang": probe.BINARY,
                    "module": probe.MODULE,
                    "profile": probe.digest(HERE / "re2.sb"),
                    "documents": len(corpus.CASES),
                    "expected": corpus.EXPECTED,
                    "request": m.digest(request),
                    "request_cost": m.cost(request),
                    "responses": digests,
                    "packet_digest": m.digest(packet),
                    "offline_replay": m.digest(expanded),
                    "expanded": m.cost(raw),
                    "packet": m.cost(packet),
                    "samples": timings,
                    "medians": {k: statistics.median(v) for k, v in timings.items()},
                },
                sort_keys=True,
                indent=2,
            )
        )


if __name__ == "__main__":
    main()
