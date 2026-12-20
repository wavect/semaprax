"""Compare cold and persistent full-check startup on two exact compilers."""

import argparse
import importlib.util
import json
from pathlib import Path
import re
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "session_measure", HERE.parent / "sessions" / "measure.py"
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

PROFILES = {
    "simple": 'module probe;\n@id("app.main") fn main() -> i64 { 42 }\n',
    "mixed": """module probe;
@id("app.main") fn main() -> i64 {
    if "hello" == "hello" && 'a' == 'a' && true { 40 + 2 } else { 0 }
}
""",
}


def validate(full, verdict, source, request):
    doc = m.decode(full)
    m.require(
        type(doc) is dict
        and doc.get("schema") == "semaprax.check-batch.v1"
        and type(doc.get("items")) is list
        and len(doc["items"]) == 1,
        "full envelope",
    )
    item = doc["items"][0]
    m.require(
        type(item) is dict
        and type(item.get("index")) is int
        and item["index"] == 0
        and item.get("source") == m.sha(source)
        and type(item.get("exit")) is int
        and item["exit"] == 0
        and type(item.get("rows")) is list
        and len(item["rows"]) == 1,
        "full item",
    )
    footer = item["rows"][0]
    m.require(
        type(footer) is dict
        and set(footer) == {"status", "path", "revision"}
        and footer["status"] == "verified"
        and footer["path"] == "probe.spx"
        and type(footer["revision"]) is str
        and re.fullmatch(r"sha256:[0-9a-f]{64}", footer["revision"]),
        "footer",
    )
    m.verdict(verdict, request, [item])
    return footer["revision"]


def cold(args, root, env, request):
    with (
        tempfile.TemporaryFile(dir=root) as out,
        tempfile.TemporaryFile(dir=root) as err,
    ):
        start = time.monotonic_ns()
        proc = subprocess.run(
            args,
            cwd=root,
            env=env,
            input=request,
            stdout=out,
            stderr=err,
            timeout=m.TIMEOUT,
        )
        elapsed = time.monotonic_ns() - start
        m.require(
            out.tell() <= m.LIMIT and err.tell() == 0, "checker output limit or stderr"
        )
        out.seek(0)
        return proc.returncode, out.read(), elapsed


def run(previous, compiler, scratch):
    m.require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        previous=previous,
        compiler=compiler,
        script=Path(__file__).resolve(),
        session_driver=Path(m.__file__),
        fixtures=m.LADDER / "measure.py",
    )
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    tools = {"previous": previous, "compiler": compiler}
    m.require(len(PROFILES) == 2 and all(PROFILES.values()), "invalid profile set")
    samples = []
    baselines = {}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        for repeat in range(4):
            observations = {}
            for profile, source in PROFILES.items():
                raw_source = source.encode()
                frame = m.wire([source])
                lanes = [
                    ("previous", "full"),
                    ("previous", "verdict"),
                    ("compiler", "full"),
                    ("compiler", "verdict"),
                ]
                outputs = {}
                timings = {}
                for name, mode in lanes[repeat:] + lanes[:repeat]:
                    flag = "--batch-json" if mode == "full" else "--verdict-json"
                    rc, reply, elapsed = cold(
                        [tools[name], "check", flag], root, env, frame
                    )
                    m.require(rc == 0, "cold status")
                    outputs[(name, mode)] = reply
                    timings[name + "_" + mode] = elapsed
                for name in tools:
                    validate(
                        outputs[(name, "full")],
                        outputs[(name, "verdict")],
                        raw_source,
                        frame,
                    )
                    pair = (outputs[(name, "full")], outputs[(name, "verdict")])
                    if profile not in baselines:
                        baselines[profile] = pair
                    m.require(
                        pair == baselines[profile], "compiler or pass output drift"
                    )
                sessions = {}
                for name in (
                    ["previous", "compiler"]
                    if repeat % 2 == 0
                    else ["compiler", "previous"]
                ):
                    sessions[name] = m.exchange(
                        tools[name],
                        root,
                        env,
                        False,
                        [frame] * 4,
                        [outputs[(name, "full")]] * 4,
                        0,
                    )
                    m.require(len(sessions[name]) == 4, "missing session observations")
                observations[profile] = dict(cold_ns=timings, session_ns=sessions)
            m.require(
                set(observations) == set(PROFILES), "missing profile observations"
            )
            samples.append(observations)
    m.require(len(samples) == 4 and len(baselines) == len(PROFILES), "missing passes")
    m.require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    profiles = {}
    for name, source in PROFILES.items():
        full, verdict = baselines[name]
        profiles[name] = dict(
            source=m.sha(source.encode()),
            request=m.sha(m.wire([source])),
            full_reply=m.sha(full),
            verdict_reply=m.sha(verdict),
            revision=m.decode(full)["items"][0]["rows"][0]["revision"],
            session_args=["check", "--session-json"],
        )
    return dict(
        schema="semaprax.check-startup.v1",
        tools=pins,
        profiles=profiles,
        passes=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("previous", "compiler", "scratch"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.previous, args.compiler, args.scratch), indent=2, sort_keys=True
        )
    )
