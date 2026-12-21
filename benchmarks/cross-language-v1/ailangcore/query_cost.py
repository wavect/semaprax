"""Measure compact questions through the actual generated UTF-8 project."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import text as t  # noqa: E402

s = t.s
HOST = t.PROJECT / "query.mjs"
QUESTIONS = ["count", "width", ["byte", 3], ["find", 2, 233], ["offset", 3]]
ORDER = ["count", "width", "octet", "repeat", "prefix"]


def record(req, out, module):
    enc = {name: s.tiktoken.get_encoding(name) for name in s.ENCODINGS}

    def cost(raw):
        return dict(text=raw.decode(), **s.costs(raw, enc))

    s.require(req == s.encode([t.MESSAGE, QUESTIONS]), "wrong request")
    expected = {
        "request": "sha256:" + s.digest(req),
        "wasm": "sha256:" + module,
        "results": [t.CASES[k][-1] for k in ORDER],
    }
    s.require(
        out == json.dumps(expected, separators=(",", ":")).encode() + b"\n",
        "invalid reply",
    )
    return dict(order=ORDER, request=cost(req), reply=cost(out))


def inputs(args):
    files = [
        HOST,
        Path(__file__),
        Path(t.__file__),
        t.PROJECT / "semaprax.toml",
        *sorted((t.PROJECT / "src").glob("*.spx")),
    ]
    return dict(
        node=s.pin(args.node),
        compiler=s.pin(args.compiler),
        files={str(p.relative_to(s.ROOT)): s.pin(p) for p in files},
    )


def run(args, work):
    tools = inputs(args)
    s.invoke([args.compiler, "build", t.PROJECT, "--target", "web", "-o", "pkg"], work)
    pkg = work / "pkg"
    files = {p.name: t.e.file_info(p) for p in sorted(pkg.iterdir())}
    req = s.encode([t.MESSAGE, QUESTIONS])

    def invoke():
        return s.invoke([args.node, HOST, pkg], work, data=req)

    out = invoke()
    result = record(req, out, files["app.wasm"]["sha256"])
    s.require(
        invoke() == out
        and inputs(args) == tools
        and files == {p.name: t.e.file_info(p) for p in sorted(pkg.iterdir())},
        "input or output drift",
    )
    return (
        s.encode(
            dict(
                schema="semaprax.ailangcore-query-cost.v1",
                tools=tools,
                artifacts=files,
                **result,
            )
        )
        + b"\n"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("node", "compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    s.require(
        all(p is None or p.is_absolute() for p in vars(args).values()),
        "absolute paths required",
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        data = run(args, Path(dest))
    if args.verify:
        s.require(t.bounded(args.verify) == data, "receipt drift")
    sys.stdout.buffer.write(data)
