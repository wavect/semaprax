"""Small, sequential, process-inclusive checks of flat arguments and deep expressions."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
import time

SIZES = (4, 64, 127, 128, 129, 160)
LANES = ("ailang", "previous", "compiler")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def file_sha(path):
    require(path.is_absolute() and path.is_file(), "absolute tools required")
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def sources(shape, size):
    require(shape in ("width", "depth") and size in SIZES, "outside trial bounds")
    params = ", ".join(f"v{i}: bool" for i in range(size))
    args = ", ".join(["a < b"] * size)
    if shape == "width":
        expr = f"pick({args})"
        ail = f"pure func pick({params}) -> bool {{ v0 }}\n"
        spx = f'@id("wide.pick") fn pick({params}) -> bool {{ v0 }}\n'
    else:
        expr = " && ".join(["true"] * size)
        ail = spx = ""
    a = f"module probe\n{ail}export pure func compare(a: int, b: int) -> bool {{ {expr} }}\n"
    s = f"""module wide;
{spx}@id("wide.test") fn test(a: i64, b: i64) -> bool {{ {expr} }}
@id("app.main") fn main() -> i64 {{ if test(1,2) {{ 1 }} else {{ 0 }} }}
"""
    return {"ailang": a.encode(), "compiler": s.encode(), "previous": s.encode()}


def unique(items):
    result = {}
    for key, value in items:
        require(key not in result, "duplicate JSON key")
        result[key] = value
    return result


def classify(lane, rc, out, err, source):
    require(
        lane in LANES and not err and out.endswith(b"\n"), "invalid checker process"
    )
    doc = json.loads(out, object_pairs_hook=unique)
    require(type(doc) is dict, "malformed output")
    if lane == "ailang":
        require(
            rc == 0
            and doc.get("file") == "probe.ail"
            and doc.get("passed") is True
            and type(doc.get("error_count")) is int
            and doc["error_count"] == 0
            and doc.get("errors") == [],
            "AILANG did not accept paired fixture",
        )
        return "accepted"
    require(doc.get("path") == "probe.spx", "wrong diagnostic path")
    if rc == 0:
        require(
            doc.get("status") == "verified"
            and re.fullmatch(r"sha256:[0-9a-f]{64}", doc.get("revision", "")),
            "invalid verified footer",
        )
        return "accepted"
    span = doc["location"]
    require(
        rc == 1
        and doc["code"] == "SPX-P207"
        and doc["severity"] == "error"
        and type(span["start"]) is int
        and type(span["end"]) is int
        and 0 <= span["start"] < span["end"] <= len(source),
        "unexpected diagnostic",
    )
    return "SPX-P207"


def trial(lane, tool, source, scratch):
    suffix = "ail" if lane == "ailang" else "spx"
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        path = work / f"probe.{suffix}"
        path.write_bytes(source)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        cmd = (
            [tool, "check", "--json", path.name]
            if lane == "ailang"
            else [tool, "check", path.name, "--json"]
        )
        with (
            tempfile.TemporaryFile(dir=root) as out,
            tempfile.TemporaryFile(dir=root) as err,
        ):
            start = time.monotonic_ns()
            p = subprocess.run(
                cmd,
                cwd=work,
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=out,
                stderr=err,
                timeout=15,
            )
            elapsed = time.monotonic_ns() - start
            require(
                out.tell() <= 65536 and err.tell() <= 65536, "output exceeded limit"
            )
            out.seek(0)
            err.seek(0)
            raw = out.read()
            outcome = classify(lane, p.returncode, raw, err.read(), source)
        require(path.read_bytes() == source, "source changed")
    return {
        "source": sha(source),
        "bytes": len(source),
        "outcome": outcome,
        "response": sha(raw),
        "response_bytes": len(raw),
    }, elapsed


def validate_batch(raw, rc, stderr, facts):
    require(not stderr and raw.endswith(b"\n"), "invalid batch streams")
    doc = json.loads(raw, object_pairs_hook=unique)
    require(
        set(doc) == {"schema", "items"} and doc["schema"] == "semaprax.check-batch.v1",
        "invalid schema",
    )
    require(
        type(doc["items"]) is list and len(doc["items"]) == len(facts),
        "batch cardinality",
    )
    exits = [int(f["outcome"] != "accepted") for f in facts]
    require(rc == max(exits), "incorrect status")
    for i, (item, expected) in enumerate(zip(doc["items"], facts, strict=True)):
        require(
            set(item) == {"index", "source", "rows", "exit"}
            and type(item["index"]) is int
            and item["index"] == i
            and type(item["exit"]) is int
            and item["exit"] == exits[i]
            and item["source"] == expected["source"]
            and type(item["rows"]) is list,
            "incorrect item",
        )
        # Each ordinary fixture has one compact UTF-8 JSON row. Recreate
        # its LF terminator, retaining object key order, and check its hash.
        wire = b"".join(
            json.dumps(row, ensure_ascii=False, separators=(",", ":")).encode() + b"\n"
            for row in item["rows"]
        )
        require(sha(wire) == expected["response"], "standalone response mismatch")


def batch(tool, rows, scratch):
    src = [sources(r["shape"], r["n"])["compiler"].decode() for r in rows]
    request = json.dumps(src, separators=(",", ":")).encode()
    facts = [r["checks"]["compiler"] for r in rows]
    times = []
    digest = None
    for _ in range(2):
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
            with (
                tempfile.TemporaryFile(dir=root) as out,
                tempfile.TemporaryFile(dir=root) as err,
            ):
                start = time.monotonic_ns()
                p = subprocess.run(
                    [tool, "check", "--batch-json"],
                    input=request,
                    cwd=root,
                    env=env,
                    stdout=out,
                    stderr=err,
                    timeout=15,
                )
                times.append(time.monotonic_ns() - start)
                require(
                    out.tell() <= 65536 and err.tell() <= 65536, "batch output limit"
                )
                out.seek(0)
                err.seek(0)
                raw = out.read()
                validate_batch(raw, p.returncode, err.read(), facts)
                require(digest is None or digest == sha(raw), "batch drift")
                digest = sha(raw)
    return dict(
        items=len(rows),
        request=sha(request),
        response=digest,
        request_bytes=len(request),
        response_bytes=len(raw),
        individual_source_bytes=sum(f["bytes"] for f in facts),
        individual_response_bytes=sum(f["response_bytes"] for f in facts),
        wall_ns=times,
        individual_wall_ns=[
            sum(r["wall_ns"]["compiler"][i] for r in rows) for i in range(2)
        ],
    )


def measure(tools, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    paths = {**tools, "script": Path(__file__).resolve()}
    pins = {k: file_sha(v) for k, v in paths.items()}
    require(pins["compiler"] != pins["previous"], "need distinct compiler binaries")
    rows = []
    for shape in ("width", "depth"):
        for n in SIZES:
            pair = sources(shape, n)
            results = {}
            elapsed = {key: [] for key in LANES}
            for repeat in range(2):
                for lane in LANES if repeat == 0 else reversed(LANES):
                    facts, ns = trial(lane, tools[lane], pair[lane], scratch)
                    too_deep = shape == "depth" and n >= 128 and lane != "ailang"
                    too_wide = shape == "width" and n > 128 and lane == "previous"
                    expected = "SPX-P207" if too_deep or too_wide else "accepted"
                    require(
                        facts["outcome"] == expected,
                        f"unexpected {shape} {n} {lane} outcome",
                    )
                    require(
                        results.setdefault(lane, facts) == facts,
                        "inconsistent checker result",
                    )
                    elapsed[lane].append(ns)
            rows.append(dict(shape=shape, n=n, checks=results, wall_ns=elapsed))
    comparison = batch(tools["compiler"], rows, scratch)
    require(pins == {k: file_sha(v) for k, v in paths.items()}, "tool drift")
    return dict(
        schema="semaprax.ailang-nesting.v1", tools=pins, rows=rows, batch=comparison
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (*LANES, "scratch"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    print(
        json.dumps(
            measure({k: getattr(args, k) for k in LANES}, args.scratch),
            sort_keys=True,
            indent=2,
        )
    )
