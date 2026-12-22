"""Pinned AILANG structured information-flow checker probes."""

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
pure func email(raw: string) -> string<email> { raw }
pure func gate(body: string{not email}) -> string { body }
pure func take(r: { a: string{not email}, b: string }) -> string { r.a }
type Pair = Pair(string<email>, string) | Empty
type Session = { private: string<email>, public: string }
pure func forward(r: {private: string, public: string}) -> {private: string, public: string} { r }
"""
# Each value is an independent program body and its expected checker verdict.
CASES = {
    "record-private": (
        'let r = { private: email("x"), public: "ok" } in gate(r.private)',
        False,
    ),
    "record-public": (
        'let r = { private: email("x"), public: "ok" } in gate(r.public)',
        False,
    ),
    "declared-public": ("gate(r.public)", True),
    "declared-private": ("gate(r.private)", False),
    "record-forward-private": (
        'let r = { private: email("x"), public: "ok" } in let s = forward(r) in gate(s.private)',
        False,
    ),
    "record-forward-public": (
        'let r = { private: email("x"), public: "ok" } in let s = forward(r) in gate(s.public)',
        False,
    ),
    "update-overwrite": (
        'let r = { a: email("x"), b: "ok" } in let s = { r | a: "clean" } in gate(s.a)',
        False,
    ),
    "update-copy": (
        'let r = { a: email("x"), b: "ok" } in let s = { r | b: r.a } in gate(s.b)',
        False,
    ),
    "sink-position-matched": ('take({ a: "ok", b: email("x") })', True),
    "sink-position-swapped": ('take({ a: email("x"), b: "ok" })', False),
    "variant-private": (
        'match Pair(email("x"), "ok") { Pair(a, b) => gate(a), Empty => "" }',
        False,
    ),
    "variant-public": (
        'match Pair(email("x"), "ok") { Pair(a, b) => gate(b), Empty => "" }',
        False,
    ),
    "variant-secret-tag": (
        'match (if email("x") == "x" then Pair(email("x"), "ok") else Empty) { Pair(a, b) => gate("yes"), Empty => gate("no") }',
        True,
    ),
    "variant-clean-tag": (
        'match (if "x" == "x" then Pair(email("x"), "ok") else Empty) { Pair(a, b) => gate("yes"), Empty => gate("no") }',
        True,
    ),
    "payload-guard": (
        'match Pair(email("x"), "ok") { Pair(a, b) => gate(if a == "x" then "yes" else "no"), Empty => "" }',
        True,
    ),
    "clean-guard": (
        'match Pair(email("x"), "ok") { Pair(a, b) => gate(if b == "x" then "yes" else "no"), Empty => "" }',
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
        for index, (name, (body, expected)) in enumerate(CASES.items()):
            folder = base / str(index)
            folder.mkdir()
            function = (
                "observe(r: Session)" if name.startswith("declared-") else "main()"
            )
            source = (
                PRELUDE
                + "export pure func "
                + function
                + " -> string { "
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
        "schema": "semaprax.ailang-ifc-structured.v1",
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
