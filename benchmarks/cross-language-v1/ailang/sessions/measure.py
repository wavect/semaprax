"""Measure sequential, isolated checks and interactive response boundaries."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
LADDER = HERE.parent / "nesting"
spec = importlib.util.spec_from_file_location("ladder", LADDER / "measure.py")
ladder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ladder)
sys.path.insert(0, str(HERE.parents[1] / "kodo"))
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402

require = ladder.require
sha = ladder.sha
TIMEOUT = 15
LIMIT = 262144


def wire(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def decode(raw):
    require(raw.count(b"\n") == 1 and raw.endswith(b"\n"), "reply framing")
    return json.loads(raw, object_pairs_hook=ladder.unique)


def verdict(raw, request, items):
    doc = decode(raw)
    expected = []
    for item in items:
        rows = list(item["rows"])
        if item["exit"] == 0:
            require(rows.pop()["status"] == "verified", "missing full footer")
        expected.append([item["exit"], *rows])
    # Comparing serialized values also rejects bool for integer and key reorder.
    require(
        wire(doc)
        == wire(
            dict(
                schema="semaprax.check-verdict.v1", request=sha(request), items=expected
            )
        ),
        "verdict disagrees with full response",
    )


def brief(raw, item):
    expected = [item["exit"]]
    for diagnostic in item["rows"]:
        if diagnostic.get("status") == "verified":
            continue
        loc = diagnostic.get("location")
        expected.append(
            [
                diagnostic["severity"],
                diagnostic["code"],
                None if loc is None else [loc["start"], loc["end"]],
                diagnostic["message"],
            ]
        )
    require(wire(decode(raw)) == wire(expected), "brief diagnostic drift")


def cold(cmd, work, env, request=None):
    start = time.monotonic_ns()
    proc = subprocess.run(
        cmd,
        cwd=work,
        env=env,
        input=request,
        stdin=subprocess.DEVNULL if request is None else None,
        capture_output=True,
        timeout=TIMEOUT,
    )
    elapsed = time.monotonic_ns() - start
    require(not proc.stderr and len(proc.stdout) <= LIMIT, "checker process")
    return proc.returncode, proc.stdout, elapsed


def exchange(tool, work, env, compact, frames, expected, exit_code):
    args = [tool, "check", "--session-json"]
    if compact:
        args.append("--verdict-json")
    times = []
    start = time.monotonic_ns()
    with subprocess.Popen(
        args,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        cwd=work,
        env=env,
        bufsize=0,
    ) as p:
        try:
            for i, (frame, correct) in enumerate(zip(frames, expected, strict=True)):
                if i:
                    start = time.monotonic_ns()
                require(len(frame) < 8192, "fixture pipe limit")
                require(p.stdin.write(frame + b"\n") == len(frame) + 1, "short request")
                data = bytearray()
                while not data.endswith(b"\n"):
                    left = TIMEOUT - (time.monotonic_ns() - start) / 1e9
                    require(
                        left > 0 and select.select([p.stdout], [], [], left)[0],
                        "reply timeout",
                    )
                    part = os.read(p.stdout.fileno(), 65536)
                    require(
                        part and len(data) + len(part) <= LIMIT, "reply limit or EOF"
                    )
                    data.extend(part)
                times.append(time.monotonic_ns() - start)
                require(data == correct, "session reply differs from cold check")
            p.stdin.close()
            require(
                p.wait(timeout=TIMEOUT) == exit_code
                and not p.stderr.read()
                and not p.stdout.read(),
                "session final status or trailing data",
            )
        finally:
            if p.poll() is None:
                p.kill()
                p.wait()
    return times


def check_reference(item, ref, long_chains):
    """Keep old accepted receipts binding; admit only the three known old refusals."""
    previous = ref["checks"]["compiler"]
    if long_chains:
        require(
            item["source"] == previous["source"] and item["exit"] == 0,
            "long-chain fixture must succeed with the original source",
        )
    if long_chains and previous["outcome"] == "SPX-P207":
        require(
            ref["shape"] == "depth" and ref["n"] in (128, 129, 160),
            "unexpected historical refusal",
        )
        return
    require(
        item["source"] == previous["source"]
        and sha(b"".join(wire(r) + b"\n" for r in item["rows"])) == previous["response"]
        and item["exit"] == int(previous["outcome"] != "accepted"),
        "standalone drift",
    )


def current_standalone(spx, work, env, source, item):
    path = Path(work) / "probe.spx"
    path.write_bytes(source)
    rc, raw, _ = cold([spx, "check", path.name, "--json"], work, env)
    require(
        rc == 0
        and path.read_bytes() == source
        and raw == b"".join(wire(row) + b"\n" for row in item["rows"]),
        "current standalone drift",
    )
    path.unlink()


def measure(spx, ailang, scratch, long_chains=False):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=spx,
        ailang=ailang,
        script=Path(__file__).resolve(),
        fixtures=LADDER / "measure.py",
        reference=LADDER / "local.json",
    )
    pins = {k: ladder.file_sha(p) for k, p in files.items()}
    reference = json.loads(
        files["reference"].read_bytes(), object_pairs_hook=ladder.unique
    )
    require(
        pins["ailang"] == reference["tools"]["ailang"]
        and pins["fixtures"] == reference["tools"]["script"],
        "reference drift",
    )
    counter = TokenCounter()
    identities = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(t["package_version"] == "0.12.0" for t in identities), "tokenizer version"
    )
    rows = reference["rows"]
    require(
        [(r["shape"], r["n"]) for r in rows]
        == [(s, n) for s in ["width", "depth"] for n in ladder.SIZES],
        "fixture order",
    )
    pairs = [ladder.sources(r["shape"], r["n"]) for r in rows]
    labels = [r["shape"] + str(r["n"]) for r in rows]
    for name, src in [
        (
            "warning",
            'module demo;\nfn unused() -> i64 { 7 }\n@id("app.main") fn main() -> i64 { 0 }\n',
        ),
        ("parse", "module ?"),
        (
            "type",
            'module demo;\n@id("app.main") fn main() -> i64 { wrong + missing }\n',
        ),
    ]:
        pairs.append(dict(compiler=src.encode()))
        labels.append(name)
    sources = [pair["compiler"].decode() for pair in pairs]
    frames = [wire([s]) for s in sources]
    names = ["full", "verdict"]
    options = ["--batch-json", "--verdict-json"]
    samples = []
    baseline = None
    for repeat in range(4):
        measurements = []
        replies = {name: [] for name in names}
        times = {name: [] for name in [*names, "ailang", "brief"]}
        items = []
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
            path = Path(root) / "probe.ail"
            for i, (pair, frame) in enumerate(zip(pairs, frames, strict=True)):
                lanes = [0, 1, 2, 3] if i < len(rows) else [0, 1, 3]
                row = dict(
                    case=labels[i],
                    input=cost(counter, frame + b"\n"),
                    cold_input=cost(counter, frame),
                    brief_input=cost(counter, pair["compiler"]),
                )
                status = {}
                for lane in lanes[repeat:] + lanes[:repeat]:
                    if lane == 3:
                        status["brief"], short, ns = cold(
                            [spx, "check", "--brief-json"], root, env, pair["compiler"]
                        )
                        times["brief"].append(ns)
                        row["brief"] = cost(counter, short)
                    elif lane == 2:
                        path.write_bytes(pair["ailang"])
                        rc, raw, ns = cold(
                            [ailang, "check", "--json", path.name], root, env
                        )
                        ladder.classify("ailang", rc, raw, b"", pair["ailang"])
                        require(
                            path.read_bytes() == pair["ailang"]
                            and sha(raw) == rows[i]["checks"]["ailang"]["response"],
                            "AILANG drift",
                        )
                        row["ailang_input"] = cost(counter, pair["ailang"])
                        row["ailang"] = cost(counter, raw)
                        times["ailang"].append(ns)
                        path.unlink()
                    else:
                        name = names[lane]
                        status[name], raw, ns = cold(
                            [spx, "check", options[lane]], root, env, frame
                        )
                        times[name].append(ns)
                        replies[name].append(raw)
                        row[name] = cost(counter, raw)
                doc = decode(replies["full"][i])
                require(
                    doc["schema"] == "semaprax.check-batch.v1"
                    and len(doc["items"]) == 1,
                    "full response",
                )
                item = doc["items"][0]
                require(
                    item["source"] == sha(pair["compiler"])
                    and item["index"] == 0
                    and item["exit"]
                    == status["full"]
                    == status["verdict"]
                    == status["brief"],
                    "status or source",
                )
                if i < len(rows):
                    check_reference(item, rows[i], long_chains)
                    if (
                        long_chains
                        and rows[i]["checks"]["compiler"]["outcome"] == "SPX-P207"
                    ):
                        current_standalone(spx, root, env, pair["compiler"], item)
                elif labels[i] == "warning":
                    require(
                        item["exit"] == 0 and item["rows"][0]["severity"] == "warning",
                        "missing warning",
                    )
                else:
                    require(
                        item["exit"] == 1
                        and item["rows"][0]["code"].startswith(
                            "SPX-P" if labels[i] == "parse" else "SPX-T"
                        ),
                        "diagnostic control",
                    )
                brief(short, item)
                verdict(replies["verdict"][i], frame, [item])
                row["exit"] = item["exit"]
                measurements.append(row)
                items.append(dict(item, index=i))
            batches = {}
            sessions = {}
            request = wire(sources)
            for lane in [0, 1] if repeat % 2 == 0 else [1, 0]:
                name = names[lane]
                sessions[name] = exchange(
                    spx, root, env, lane == 1, frames, replies[name], 1
                )
                rc, raw, ns = cold([spx, "check", options[lane]], root, env, request)
                require(rc == 1, "batch status")
                if lane == 1:
                    verdict(raw, request, items)
                else:
                    require(wire(decode(raw)["items"]) == wire(items), "batch drift")
                batches[name] = cost(counter, raw)
                times[name + "_batch"] = ns
            batches["input"] = cost(counter, request)
        observed = dict(rows=measurements, batch=batches)
        if baseline is None:
            baseline = observed
        require(baseline == observed, "non-timing observation drift")
        samples.append(dict(cold=times, session=sessions))
    require(pins == {k: ladder.file_sha(p) for k, p in files.items()}, "tool drift")
    return dict(
        **({"mode": "long-chains"} if long_chains else {}),
        schema="semaprax.check-sessions.v1",
        tools=pins,
        tokenizers=identities,
        **baseline,
        wall_ns=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ["compiler", "ailang", "scratch"]:
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--long-chains", action="store_true")
    args = parser.parse_args()
    print(
        json.dumps(
            measure(args.compiler, args.ailang, args.scratch, args.long_chains),
            sort_keys=True,
            indent=2,
        )
    )
