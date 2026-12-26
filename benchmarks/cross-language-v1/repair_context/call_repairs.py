"""Measure checked direct-call repairs via file diagnostics and editor batches."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common as c


CHECK = ("check", "app.spx", "--json")
SUGGEST = ("editor-buffer", "suggest", "65536")
CODE = "SPX-T203"
UNITS = ("bytes", *c.PINNED_TOKENIZERS)


def require(ok, label):
    if not ok:
        raise ValueError(label)


def fixture(n, clean):
    lines = ["module demo.app;", "", '@id("demo.add")',
             "fn add(count: i64, step: i64) -> i64 {", "    count + step", "}", ""]
    for i in range(n):
        call = "add" if clean else ("ad", "addd")[i % 2]
        lines.extend([f'@id("demo.worker{i}")', f"fn worker{i}() -> i64 {{",
                      f"    {call}({i}, 2)", "}", ""])
    total = " + ".join(f"worker{i}()" for i in range(n))
    lines.extend(['@id("demo.main")', "fn main() -> i64 {", f"    {total}", "}", ""])
    return "\n".join(lines).encode()


def rebuild(source, edits):
    result = source
    boundary = len(source) + 1
    for start, end, text, code in reversed(edits):
        require(type(start) is int and type(end) is int and 0 <= start < end < boundary,
                "unsorted, touching or out-of-range edits")
        require(code == CODE and text == "add" and source[start:end] in (b"ad", b"addd")
                and source[end:end + 1] == b"(", "unexpected call edit")
        result = result[:start] + text.encode() + result[end:]
        boundary = start
    return result


def file_edits(source, reply, remaining):
    rows = [c.strict_json(line, "check") for line in reply.splitlines()]
    require(len(rows) == remaining, "expected one diagnostic per remaining caller")
    proposals = []
    for row in rows:
        require(row["path"] == "app.spx" and row["severity"] == "error"
                and row["code"] == CODE, "unexpected file diagnostic")
        fix = row["fix"]
        require(fix["source_sha256"] == c.sha256(source) and fix["review"] is None,
                "stale or review-only proposal")
        edit, = fix["edits"]
        change = [edit["start"], edit["end"], edit["replacement"], row["code"]]
        require(c.sha256(rebuild(source, [change])) == fix["candidate_sha256"],
                "individual candidate digest mismatch")
        proposals.append(change)
    return proposals


def batch(source, reply, n):
    doc = c.strict_json(reply, "suggest")
    require(doc["schema"] == "semaprax.editor-buffer.v1" and doc["operation"] == "suggest"
            and doc["source_sha256"] == c.sha256(source), "editor envelope mismatch")
    p = doc["projection"]
    require(p["status"] == "rejected" and p["outcome"] == "checked"
            and p["candidate_warnings"] == 0 and len(p["edits"]) == n,
            "expected a complete checked batch")
    candidate = rebuild(source, p["edits"])
    require(c.sha256(candidate) == p["candidate_sha256"], "batch digest mismatch")
    return candidate, p["rounds"]


def measure(counter, data):
    return {"bytes": len(data), **{k: counter.count(data, k) for k in c.PINNED_TOKENIZERS}}


def totals(frames):
    def charge(parts):
        return {unit: sum(f[key][unit] for f in frames for key in parts) for unit in UNITS}

    return {
        "launches": len(frames),
        "requests": charge(("command", "source")),
        "replies": charge(("reply",)),
        "total": charge(("command", "source", "reply")),
        # A resident file need not travel, even when a stdin buffer must.
        "held_file_total": {
            unit: sum(f["command"][unit] + f["reply"][unit]
                      + (f["source"][unit] if f["stdin"] else 0) for f in frames)
            for unit in UNITS
        },
    }


def trial(compiler, cwd, counter, n):
    original, expected = fixture(n, False), fixture(n, True)
    path = cwd / "app.spx"
    frames = []

    def invoke(args, source, status):
        stdin = args == SUGGEST
        if not stdin:
            path.write_bytes(source)
        result = subprocess.run([*compiler, *args], cwd=cwd, input=source if stdin else b"",
                                capture_output=True, timeout=30)
        require(result.returncode == status and not result.stderr and result.stdout.endswith(b"\n"),
                f"{args} returned {result.returncode}: {result.stderr[:256]!r}")
        if not stdin:
            require(path.read_bytes() == source, "file changed during check")
        command = ("semaprax " + " ".join(args) + "\n").encode()
        frames.append({
            "argv": args, "stdin": stdin, "status": status,
            "source_sha256": c.sha256(source), "reply_sha256": c.sha256(result.stdout),
            "command": measure(counter, command), "source": measure(counter, source),
            "reply": measure(counter, result.stdout),
        })
        return result.stdout

    def recheck(candidate):
        require(candidate == expected, "reconstruction differs from independent clean source")
        footer = c.strict_json(invoke(CHECK, candidate, 0), "clean check")
        require(footer["status"] == "verified" and footer["path"] == "app.spx"
                and footer["revision"], "expected a clean verified module")

    # Diagnostic Edits v1 requires fresh diagnostics after each individual fix.
    working = original
    for remaining in range(n, 0, -1):
        proposals = file_edits(working, invoke(CHECK, working, 1), remaining)
        if remaining == n:
            # Price a hypothetical client combining disjoint original proposals.
            # The compiler did not certify their combination in that reply.
            require(rebuild(original, sorted(proposals)) == expected, "combined edits mismatch")
        working = rebuild(working, proposals[:1])
    recheck(working)
    sequential = list(range(len(frames)))
    path.unlink()
    candidate, rounds = batch(original, invoke(SUGGEST, original, 0), n)
    recheck(candidate)
    require(frames[-1]["reply_sha256"] == frames[sequential[-1]]["reply_sha256"],
            "clean rechecks disagree")
    routes = {
        "file_sequential": sequential,
        "file_combined_estimate": [0, sequential[-1]],
        "editor": [len(frames) - 2, len(frames) - 1],
    }
    return {
        "calls": n, "editor_rounds": rounds, "frames": frames,
        "routes": {name: {"frames": indices, **totals([frames[i] for i in indices])}
                   for name, indices in routes.items()},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    args = parser.parse_args()
    compiler = c.compiler_argv(args.semaprax)
    counter = c.TokenCounter()
    report = {
        "compiler_sha256": c.file_sha256(Path(compiler[0])),
        "driver_sha256": c.file_sha256(Path(__file__)),
        "vocabularies": {k: counter.identity(k) for k in c.PINNED_TOKENIZERS},
    }
    with tempfile.TemporaryDirectory(prefix="call-repairs-") as work:
        report["cases"] = [trial(compiler, Path(work), counter, n) for n in (1, 6, 16)]
    require(c.file_sha256(Path(compiler[0])) == report["compiler_sha256"], "compiler changed")
    sys.stdout.buffer.write(c.dumps(report))


if __name__ == "__main__":
    main()
