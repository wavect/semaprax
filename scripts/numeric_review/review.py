"""Compare live checked numeric results against an independent fixed corpus."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import resource
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import corpus  # noqa: E402

STD = HERE.parents[1] / "std/num/src/num.spx"
LIMIT = 1 << 20
LANES = ("interpreter", "O0", "O2", "wasm")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def encode(value):
    return (
        json.dumps(
            value, separators=(",", ":"), sort_keys=True, allow_nan=False
        ).encode()
        + b"\n"
    )


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def file_digest(path):
    require(path.is_absolute() and path.is_file(), "absolute regular file required")
    with path.open("rb") as f:
        return "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()


def read(path):
    require(
        path.is_absolute() and path.is_file() and not path.is_symlink(),
        "regular file required",
    )
    with path.open("rb") as f:
        data = f.read(LIMIT + 1)
    require(0 < len(data) <= LIMIT, "bad file size")
    return data


def run(root, tool, *args):
    def limit_file():
        size = 8 * LIMIT
        resource.setrlimit(resource.RLIMIT_FSIZE, (size, size))

    with (
        tempfile.TemporaryFile(dir=root) as out,
        tempfile.TemporaryFile(dir=root) as err,
    ):
        proc = subprocess.run(
            [tool, *args],
            cwd=root,
            env={
                "PATH": "/usr/bin:/bin",
                "TMPDIR": str(root),
                "HOME": str(root),
                "LC_ALL": "C",
            },
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            preexec_fn=limit_file,
            timeout=60,
        )
        require(proc.returncode == 0, f"{tool.name} failed, exit {proc.returncode}")
        out.seek(0)
        data = out.read(LIMIT + 1)
        require(len(data) <= LIMIT, "oversize transcript")
        return data


def outcome(value):
    require(
        re.fullmatch(
            r"ok\|(?:0|-?[1-9][0-9]{0,18})|semaprax\.[a-z_]{1,48}\.v1\|[1-9][0-9]{0,9}",
            value,
        ),
        "invalid observation",
    )
    if value.startswith("ok|"):
        require(corpus.MIN <= int(value[3:]) <= corpus.MAX, "out-of-range result")
    return value


def transcript(ids, wire):
    lines = wire.decode("ascii").split("\n")
    require(len(lines) == len(ids) + 1 and lines[-1] == "", "wrong transcript size")
    result = []
    for stable, line in zip(ids, lines[:-1], strict=True):
        key, sep, value = line.partition("|")
        require(sep and key == stable, "wrong case order")
        result.append(outcome(value))
    return result


def interpreted(document, stable, revision):
    p = document["payload"]
    require(
        p["function"]["stable_id"] == stable
        and p["source"]["revision"] == revision
        and p["arguments"] == [],
        "wrong interpreter selection",
    )
    result = p["outcome"]
    if result["kind"] == "returned":
        require(
            result["type"] == "i64" and type(result["value"]) is str, "invalid scalar"
        )
        return outcome("ok|" + result["value"])
    require(result["kind"] == "failed", "unavailable observation")
    status = result["status"]
    require(type(status["code"]) is int, "bad code")
    return outcome(status["domain_id"] + "|" + str(status["code"]))


def evaluate(root, tools, rows, source):
    ids = [row.stable for row in rows]
    require(len(set(ids)) == len(ids) and 1 <= len(ids) <= 32, "invalid cases")
    (root / "input.spx").write_bytes(source)
    require(not run(root, tools["helper"], *ids), "unexpected helper output")
    revision = json.loads(read(root / "graph.json"))["revision"]
    seen = {
        "interpreter": [
            interpreted(
                json.loads(read(root / f"observation-{i}.json")), stable, revision
            )
            for i, stable in enumerate(ids)
        ]
    }

    calls = "".join(
        f'    observe("{stable}", spx_decl_{stable.encode().hex()});\n'
        for stable in ids
    )
    program = read(root / "generated.c") + b"\n" + read(HERE / "native.c")
    (root / "probe.c").write_bytes(
        program + b"\nint main(void) {\n" + calls.encode() + b"    return 0;\n}\n"
    )
    # A single compile-and-link invocation gives the Darwin linker a random
    # temporary object name. At O0 that name can survive in the signed image.
    # Select a stable relative object name and bind both artifacts.
    for mode in ("O0", "O2"):
        run(
            root,
            tools["clang"],
            "-std=c11",
            "-DSPX_NO_ENTRY_WRAPPER",
            "-" + mode,
            "-c",
            "probe.c",
            "-o",
            mode + ".o",
        )
        run(root, tools["clang"], mode + ".o", "-o", mode)
        seen[mode] = transcript(ids, run(root, root / mode))
    (root / "web.mjs").write_bytes(read(HERE / "web.mjs"))
    seen["wasm"] = transcript(ids, run(root, tools["node"], "web.mjs", *ids))

    artifacts = {
        name: file_digest(root / name)
        for name in (
            "input.spx",
            "cases.spx",
            "graph.json",
            "generated.c",
            "probe.c",
            "O0.o",
            "O2.o",
            "O0",
            "O2",
            "web/app.wasm",
            "web/semaprax.js",
            "web/semaprax.bindings.js",
        )
    }
    require(artifacts["input.spx"] == digest(source), "input changed")
    return dict(artifacts=artifacts, revision=revision, cases=compare(rows, seen))


def compare(rows, seen):
    require(
        set(seen) == set(LANES) and all(len(v) == len(rows) for v in seen.values()),
        "missing lane or case",
    )
    return [
        dict(
            id=row.stable,
            expression=row.expression,
            expected=row.expected,
            observed={lane: outcome(seen[lane][index]) for lane in LANES},
        )
        for index, row in enumerate(rows)
    ]


def identities(tools):
    return dict(
        tools={name: file_digest(path) for name, path in tools.items()},
        sources={
            name: file_digest(HERE / name)
            for name in ("review.py", "corpus.py", "observe.rs", "native.c", "web.mjs")
        },
        library=file_digest(STD),
        python=sys.version.split()[0],
    )


def study(tools, scratch):
    require(
        scratch.is_absolute() and scratch.is_dir() and not scratch.is_symlink(),
        "private absolute scratch required",
    )
    identity = identities(tools)
    modules = {}
    for name, rows, source in corpus.modules(read(STD).decode()):
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            modules[name] = evaluate(Path(root), tools, rows, source)
    require(identity == identities(tools), "tool or input drift")
    return dict(schema="semaprax.numeric-review.v1", identity=identity, modules=modules)


def project(report, full=False, focus=None, verify=None, budget=LIMIT):
    wire = encode(report)
    require(len(wire) <= LIMIT, "receipt exceeds limit")
    if verify is not None:
        require(wire == verify, "receipt mismatch")
    rows = [
        case
        for name in sorted(report["modules"])
        for case in report["modules"][name]["cases"]
    ]
    failures = [
        case
        for case in rows
        if any(v != case["expected"] for v in case["observed"].values())
    ]
    if not full:
        summary = dict(
            schema="semaprax.numeric-review-summary.v1",
            receipt=digest(wire),
            cases=len(rows),
            mismatches=len(failures),
            first=failures[0] if failures else None,
        )
        if focus is not None:
            selection = [case for case in rows if case["id"] == focus]
            require(len(selection) == 1, "unknown case")
            summary["witness"] = selection[0]
        wire = encode(summary)
    require(len(wire) <= budget <= LIMIT, "output budget exceeded")
    return int(bool(failures)), wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("helper", "clang", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    view = parser.add_mutually_exclusive_group()
    view.add_argument("--full", action="store_true")
    view.add_argument("--focus", metavar="STABLE_ID")
    parser.add_argument("--verify", type=Path, metavar="FULL_RECEIPT")
    parser.add_argument("--max-bytes", type=int, default=LIMIT)
    args = parser.parse_args()
    try:
        verify = read(args.verify) if args.verify else None
        tools = dict(helper=args.helper, node=args.node, clang=args.clang)
        receipt = study(tools, args.scratch)
        status, wire = project(receipt, args.full, args.focus, verify, args.max_bytes)
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        subprocess.SubprocessError,
        RecursionError,
    ) as exc:
        print(f"numeric review refused ({exc})", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(wire)
    return status


if __name__ == "__main__":
    sys.exit(main())
