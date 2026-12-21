"""Pinned AILANG nested information-flow checker probes."""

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

PRELUDE = """module probe
pure func gate(body: string{not email}) -> string { body }
type Inner = { private: string<email>, public: string }
type Public = { private: string, public: string }
type Outer = { inner: Inner, other: Public }
pure func forward(r: Outer) -> Outer { r }
pure func take(r: {inner: {private: string{not email}, public: string}, other: Public}) -> string { r.inner.private }
pure func takePublic(r: {inner: {private: string, public: string{not email}}, other: Public}) -> string { r.inner.public }
"""
CASES = {
    "declared-private": ("gate(r.inner.private)", False),
    "declared-public": ("gate(r.inner.public)", True),
    "sibling-record": ("gate(r.other.private)", True),
    "forward-private": ("let s = forward(r) in gate(s.inner.private)", False),
    "forward-public": ("let s = forward(r) in gate(s.inner.public)", True),
    "overwrite": (
        'let inner = { r.inner | private: "clean" } in let s = { r | inner: inner } in gate(s.inner.private)',
        False,
    ),
    "copy": (
        "let inner = { r.inner | public: r.inner.private } in let s = { r | inner: inner } in gate(s.inner.public)",
        False,
    ),
    "position-matched": ("takePublic(r)", False),
    "position-swapped": ("take(r)", False),
    "rebuild-public": (
        "takePublic({inner: {private: r.inner.private, public: r.inner.public}, other: r.other})",
        True,
    ),
    "rebuild-private": (
        "take({inner: {private: r.inner.private, public: r.inner.public}, other: r.other})",
        False,
    ),
    "repeat": ("let first = gate(r.inner.public) in gate(r.inner.private)", False),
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
        for index, (name, (body, expected)) in enumerate(CASES.items()):
            folder = base / str(index)
            folder.mkdir()
            source = (
                PRELUDE
                + "export pure func observe(r: Outer) -> string { "
                + body
                + " }\n"
            )
            file = folder / "probe.ail"
            file.write_text(source)
            result = release.run(args.ailang, folder, "check", "--json", "probe.ail")
            data = json.loads(result["stdout"])
            if (
                data["file"] != "probe.ail"
                or data["passed"] is not expected
                or result["exit"] != int(not expected)
                or data["error_count"] != len(data["errors"])
                or len(data["errors"]) != int(not expected)
            ):
                raise ValueError((name, result))
            if not expected and not all(
                e["file"] == "probe.ail"
                and e["code"] == "ERROR"
                and "information-flow violation: value labelled <email>" in e["message"]
                for e in data["errors"]
            ):
                raise ValueError((name, result))
            if file.read_bytes() != source.encode():
                raise ValueError("source drift")
            results[name] = {
                "sources": {"probe.ail": source},
                "bytes": len(source.encode()),
                "tokens": len(encoding.encode(source)),
                "expected": expected,
                "codes": [e["code"] for e in data["errors"]],
                "result": result,
            }
    if digest(args.ailang) != release.BINARY:
        raise ValueError("binary drift")
    return {
        "schema": "semaprax.ailang-ifc-nested.v1",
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
