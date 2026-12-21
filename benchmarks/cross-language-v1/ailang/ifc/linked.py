"""Pinned AILANG cross-module IFC checker probes; never executes probe code."""

import argparse
import hashlib
import json
from pathlib import Path
import sys
import tempfile

import tiktoken

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent))
from integers import measure as release  # noqa: E402

LIB = """module lib
export pure func gate(body: string{not email}) -> string { body }
export pure func fromInbox(raw: string) -> string<email> { raw }
export pure func wrapGate(x: string) -> string { gate(x) }
export pure func ident(x: string) -> string { x }
export pure func ignore(x: string) -> string { "clean" }
export func apply(f: string -> string, x: string) -> string { f(x) }
"""
MID = """module mid
import lib (wrapGate)
export pure func forwardGate(x: string) -> string { wrapGate(x) }
"""
CASES = {
    "renamed": ("import lib (gate as g, fromInbox)", 'g(fromInbox("evil"))', False),
    "renamed-clean": ("import lib (gate as g)", 'g("hello")', True),
    "transitive": (
        "import mid (forwardGate)\nimport lib (fromInbox)",
        'forwardGate(fromInbox("evil"))',
        False,
    ),
    "transitive-clean": ("import mid (forwardGate)", 'forwardGate("hello")', True),
    "ignored": (
        "import lib (gate, ignore, fromInbox)",
        'gate(ignore(fromInbox("evil")))',
        False,
    ),
    "ignored-clean": ("import lib (gate, ignore)", 'gate(ignore("hello"))', True),
    "higher-order": (
        "import lib (apply, gate, fromInbox)",
        'apply(gate, fromInbox("evil"))',
        False,
    ),
    "higher-order-clean": ("import lib (apply, gate)", 'apply(gate, "hello")', True),
    "alias": (
        "import lib (gate, fromInbox)",
        'let g = gate in g(fromInbox("evil"))',
        False,
    ),
    "alias-clean": ("import lib (gate)", 'let g = gate in g("hello")', True),
    "implicit-value": (
        "import lib (gate, fromInbox)",
        'gate(if fromInbox("evil") == "a" then "a" else "b")',
        True,
    ),
    "implicit-function": (
        "import lib (gate, fromInbox, ident, ignore)",
        'let f = if fromInbox("evil") == "a" then ident else ignore in gate(f("hello"))',
        True,
    ),
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def collect(args):
    if digest(args.ailang) != release.BINARY:
        raise ValueError("wrong binary")
    encoding = tiktoken.get_encoding("o200k_base")
    results = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        version = release.run(args.ailang, base, "version")
        if version["exit"] != 0 or release.RELEASE not in version["stdout"]:
            raise ValueError(version)
        for index, (name, (imports, body, expected)) in enumerate(CASES.items()):
            folder = base / str(index)
            folder.mkdir()
            sources = {
                "lib.ail": LIB,
                "mid.ail": MID,
                "app.ail": "module app\n"
                + imports
                + "\nexport func main() -> string { "
                + body
                + " }\n",
            }
            for path, source in sources.items():
                (folder / path).write_text(source)
            result = release.run(args.ailang, folder, "check", "--json", "app.ail")
            data = json.loads(result["stdout"])
            if (
                data["file"] != "app.ail"
                or data["passed"] is not expected
                or result["exit"] != int(not expected)
                or data["error_count"] != len(data["errors"])
                or len(data["errors"]) != int(not expected)
            ):
                raise ValueError((name, result))
            if not expected and not all(
                e["file"] == "app.ail"
                and e["code"] == "ERROR"
                and "information-flow violation: value labelled <email>" in e["message"]
                for e in data["errors"]
            ):
                raise ValueError((name, result))
            if any((folder / p).read_bytes() != s.encode() for p, s in sources.items()):
                raise ValueError("source drift")
            results[name] = {
                "sources": sources,
                "bytes": sum(len(s.encode()) for s in sources.values()),
                "tokens": sum(len(encoding.encode(s)) for s in sources.values()),
                "expected": expected,
                "codes": [e["code"] for e in data["errors"]],
                "result": result,
            }
    if digest(args.ailang) != release.BINARY:
        raise ValueError("binary drift")
    return {
        "schema": "semaprax.ailang-ifc-linked.v1",
        "revision": release.RELEASE,
        "binary": release.BINARY,
        "driver": digest(Path(__file__)),
        "runner": digest(Path(release.__file__)),
        "sandbox": digest(ROOT.parent / "integers/run.sb"),
        "version": version,
        "cases": results,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--ailang", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    if not args.ailang.is_absolute() or not args.scratch.is_absolute():
        raise ValueError("absolute paths required")
    sys.stdout.write(
        json.dumps(
            collect(args), sort_keys=True, ensure_ascii=False, separators=(",", ":")
        )
        + "\n"
    )
