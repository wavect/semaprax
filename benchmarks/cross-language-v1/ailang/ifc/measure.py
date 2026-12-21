"""Reproduce the v1.2.0 AILANG explicit and implicit IFC checker probes."""

import argparse
import hashlib
import json
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent))
from integers import measure as release  # noqa: E402

SANDBOX = ROOT.parent / "integers" / "run.sb"
REVISION = release.RELEASE
BINARY = release.BINARY
PINS = {
    "docs/limitation_probes/ifc_explicit_flow_control.ail": "62e7641320e7a60b6bc2a64334dff12b944de7dbf2b4f196378c53aaa36fc5f6",
    "docs/limitation_probes/ifc_implicit_flow.ail": "4697ad5fc57a389d1eb5b79f7b1b448ab61686fdfc3c55b408a16fbfa2b8b5cb",
}
PRELUDE = "module probe\npure func publish(s: string{not secret}) -> string = s\n"
CASES = {
    "direct": (
        PRELUDE + "export pure func leak(s: string<secret>) -> string = publish(s)\n",
        False,
    ),
    "helper": (
        PRELUDE
        + "pure func helper(s: string) -> string = publish(s)\nexport pure func leak(s: string<secret>) -> string = helper(s)\n",
        False,
    ),
    "ignored": (
        PRELUDE
        + 'pure func ignore(s: string) -> string = "clean"\nexport pure func leak(s: string<secret>) -> string = publish(ignore(s))\n',
        False,
    ),
    "branch": (
        PRELUDE
        + 'export pure func leak(s: string<secret>) -> string = if s == "a" then publish("a") else publish("other")\n',
        True,
    ),
    "value-selected": (
        PRELUDE
        + 'export pure func leak(s: string<secret>) -> string = publish(if s == "a" then "a" else "other")\n',
        True,
    ),
    "clean": (
        PRELUDE + "export pure func safe(s: string) -> string = publish(s)\n",
        True,
    ),
}


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def tools():
    return {
        "measure.py": digest(Path(__file__)),
        "integers/run.sb": digest(SANDBOX),
        "integers/measure.py": digest(Path(release.__file__)),
    }


def collect(args):
    require(digest(args.ailang) == BINARY, "wrong binary")
    require(
        all(digest(args.upstream / p) == h for p, h in PINS.items()),
        "wrong upstream source",
    )
    drivers = tools()
    cases = dict(CASES)
    for path in PINS:
        source = (args.upstream / path).read_bytes()
        require(hashlib.sha256(source).hexdigest() == PINS[path], "probe drift")
        cases[path] = (source.decode(), "explicit" not in path)
    results = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        version = release.run(args.ailang, base, "version")
        require(version["exit"] == 0 and REVISION in version["stdout"], version)
        for index, (name, (source, expected)) in enumerate(cases.items()):
            folder = base / str(index)
            folder.mkdir()
            relative = name if name in PINS else "probe.ail"
            file = folder / relative
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(source)
            result = release.run(args.ailang, folder, "check", "--json", relative)
            data = json.loads(result["stdout"])
            require(
                data["file"] == relative
                and data["passed"] is expected
                and result["exit"] == int(not expected),
                (name, result),
            )
            require(
                data["error_count"] == len(data["errors"]) == int(not expected),
                (name, result),
            )
            if not expected:
                error = data["errors"][0]
                require(
                    error["file"] == relative
                    and error["code"] == "ERROR"
                    and "information-flow violation: value labelled <secret>"
                    in error["message"]
                    and "string{not secret}" in error["message"],
                    (name, result),
                )
                if name == "helper":
                    require(
                        "via helper" in error["message"], "missing helper attribution"
                    )
            require(file.read_bytes() == source.encode(), "checker changed source")
            results[name] = dict(source=source, expected=expected, result=result)
    require(
        digest(args.ailang) == BINARY
        and all(digest(args.upstream / p) == h for p, h in PINS.items()),
        "input drift",
    )
    require(drivers == tools(), "driver drift")
    return dict(
        schema="semaprax.ailang-ifc.v1",
        revision=REVISION,
        binary=BINARY,
        sourcePins=PINS,
        drivers=drivers,
        version=version,
        cases=results,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("ailang", "upstream", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    require(
        all(v is None or v.is_absolute() for v in vars(args).values()),
        "absolute paths required",
    )
    raw = (
        json.dumps(
            collect(args), sort_keys=True, ensure_ascii=False, separators=(",", ":")
        ).encode()
        + b"\n"
    )
    require(len(raw) <= 131072, "oversized receipt")
    if args.verify:
        with args.verify.open("rb") as receipt:
            require(raw == receipt.read(len(raw) + 1), "receipt differs")
    sys.stdout.buffer.write(raw)
