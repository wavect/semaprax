"""Pinned imported IFC summary probes. Probe programs are checked, never run."""

import argparse
import hashlib
import json
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent))
from integers import measure as release  # noqa: E402

LIB = """module lib
export pure func gate(value: string{not email}) -> string { value }
export pure func fromInbox(raw: string) -> string<email> { raw }
export pure func first(left: string, right: string) -> string { left }
export pure func second(left: string, right: string) -> string { right }
export pure func discard(left: string, right: string) -> string { "clean" }
export pure func forward(left: string, right: string) -> string { first(left, right) }
export pure func choose(left: string, right: string) -> string { if left == "a" then right else "clean" }
"""
# Policy is measured at gate's first argument, relative to root parameter zero.
POLICIES = {
    "first_secret": ("ifc.interfaces.first_secret", "ifc.interfaces.gate", 0, "data"),
    "first_public": ("ifc.interfaces.first_public", "ifc.interfaces.gate", 0, None),
    "second_secret": ("ifc.interfaces.second_secret", "ifc.interfaces.gate", 0, "data"),
    "second_public": ("ifc.interfaces.second_public", "ifc.interfaces.gate", 0, None),
    "discard_secret": ("ifc.interfaces.discard_secret", "ifc.interfaces.gate", 0, None),
    "forward_secret": (
        "ifc.interfaces.forward_secret",
        "ifc.interfaces.gate",
        0,
        "data",
    ),
    "forward_public": ("ifc.interfaces.forward_public", "ifc.interfaces.gate", 0, None),
    "branch_secret": (
        "ifc.interfaces.branch_secret",
        "ifc.interfaces.gate",
        0,
        "control",
    ),
    "clean": ("ifc.interfaces.clean", "ifc.interfaces.gate", 0, None),
}
CASES = {
    "first_secret": 'first(fromInbox("evil"), "hello")',
    "first_public": 'first("hello", fromInbox("evil"))',
    "second_secret": 'second("hello", fromInbox("evil"))',
    "second_public": 'second(fromInbox("evil"), "hello")',
    "discard_secret": 'discard(fromInbox("evil"), "hello")',
    "forward_secret": 'forward(fromInbox("evil"), "hello")',
    "forward_public": 'forward("hello", fromInbox("evil"))',
    "branch_secret": 'choose(fromInbox("evil"), "hello")',
    "clean": 'first("hello", "hello")',
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def collect(args):
    if not args.ailang.is_absolute() or not args.scratch.is_absolute():
        raise ValueError("absolute paths required")
    if digest(args.ailang) != release.BINARY:
        raise ValueError("wrong binary")
    results = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        version = release.run(args.ailang, base, "version")
        if version["exit"] != 0 or release.RELEASE not in version["stdout"]:
            raise ValueError(version)
        for name, expr in CASES.items():
            folder = base / name
            folder.mkdir()
            sources = {
                "lib.ail": LIB,
                "app.ail": "module app\nimport lib (gate, fromInbox, first, second, discard, forward, choose)\nexport func main() -> string { gate("
                + expr
                + ") }\n",
            }
            for path, source in sources.items():
                (folder / path).write_text(source)
            iface = release.run(args.ailang, folder, "iface", "lib.ail")
            data = json.loads(iface["stdout"])
            funcs = {f["name"]: f for f in data["funcs"]}
            if (
                iface["exit"] != 0
                or data["schema"] != "ailang.iface/v2"
                or set(funcs)
                != {
                    "gate",
                    "fromInbox",
                    "first",
                    "second",
                    "discard",
                    "forward",
                    "choose",
                }
            ):
                raise ValueError((name, iface))
            if (
                any(
                    funcs[f]["ifc"]["has_return_label"]
                    for f in ("first", "second", "discard", "forward", "choose")
                )
                or "email" not in funcs["gate"]["ifc"]["params"][0]["forbidden"]
            ):
                raise ValueError((name, iface))
            result = release.run(args.ailang, folder, "check", "--json", "app.ail")
            checked = json.loads(result["stdout"])
            expected = name == "clean"
            if (
                checked["file"] != "app.ail"
                or checked["passed"] is not expected
                or result["exit"] != int(not expected)
                or checked["error_count"] != len(checked["errors"])
                or len(checked["errors"]) != int(not expected)
            ):
                raise ValueError((name, result))
            if not expected and not all(
                e["file"] == "app.ail"
                and e["code"] == "ERROR"
                and "information-flow violation: value labelled <email>" in e["message"]
                for e in checked["errors"]
            ):
                raise ValueError((name, result))
            if any((folder / p).read_bytes() != s.encode() for p, s in sources.items()):
                raise ValueError("source drift")
            results[name] = dict(
                sources=sources, iface=iface, result=result, passed=expected
            )
    if digest(args.ailang) != release.BINARY:
        raise ValueError("binary drift")
    return dict(
        schema="semaprax.ailang-ifc-interfaces.v1",
        revision=release.RELEASE,
        binary=release.BINARY,
        driver=digest(Path(__file__)),
        runner=digest(Path(release.__file__)),
        sandbox=digest(ROOT.parent / "integers/run.sb"),
        version=version,
        cases=results,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--ailang", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    sys.stdout.write(
        json.dumps(
            collect(parser.parse_args()),
            sort_keys=True,
            ensure_ascii=False,
            separators=(",", ":"),
        )
        + "\n"
    )
