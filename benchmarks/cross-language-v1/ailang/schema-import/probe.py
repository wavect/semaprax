"""Probe the pinned AILANG release's JSON and JSON Schema imports."""

import argparse
import hashlib
import json
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent))
from integers import measure as release  # noqa: E402

SOURCES = {
    "std/json": """module probe
import std/json (jn, getInt)
import std/option (Option)
export pure func main() -> Option[int] = getInt(jn(), "n")
""",
    "std/jsonschema": """module probe
import std/json (jn)
import std/jsonschema (validate)
export pure func main() -> bool {
  let errors = validate(jn(), jn());
  true
}
""",
}


def classify(module, row):
    """Classify only a consistent check response; never infer absence from noise."""
    try:
        data = json.loads(row["stdout"])
        errors = data["errors"]
        if (
            row["stderr"]
            or data["file"] != "probe.ail"
            or not isinstance(errors, list)
            or type(data["error_count"]) is not int
            or data["error_count"] != len(errors)
        ):
            return "other_failure"
        if row["exit"] == 0 and data["passed"] is True and not errors:
            return "available"
        prefix = (
            f"module loading error: failed to load {module}: "
            f"stdlib module not found: {module}\n"
        )
        if (
            row["exit"] == 1
            and data["passed"] is False
            and len(errors) == 1
            and errors[0].get("file") == "probe.ail"
            and errors[0].get("code") == "ERROR"
            and errors[0].get("message", "").startswith(prefix)
        ):
            return "missing_module"
    except (ValueError, KeyError, TypeError, AttributeError):
        pass
    return "other_failure"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def collect(binary, scratch):
    if digest(binary) != release.BINARY:
        raise ValueError("wrong binary")
    cases = {}
    with tempfile.TemporaryDirectory(dir=scratch) as dest:
        base = Path(dest)
        version = release.run(binary, base, "version")
        if (
            version["exit"] != 0
            or not version["stdout"].startswith("AILANG v1.2.0\n")
            or release.RELEASE not in version["stdout"]
        ):
            raise ValueError("unexpected version")
        for index, (module, source) in enumerate(SOURCES.items()):
            folder = base / str(index)
            folder.mkdir()
            path = folder / "probe.ail"
            path.write_bytes(source.encode())
            result = release.run(binary, folder, "check", "--json", path.name)
            if path.read_bytes() != source.encode():
                raise ValueError("source drift")
            cases[module] = {
                "source": source,
                "result": result,
                "classification": classify(module, result),
            }
    if digest(binary) != release.BINARY:
        raise ValueError("binary drift")
    return {
        "schema": "semaprax.ailang-schema-import.v1",
        "binary": release.BINARY,
        "revision": release.RELEASE,
        "version": version,
        "cases": cases,
        "driver": digest(Path(__file__)),
        "runner": digest(Path(release.__file__)),
        "sandbox": digest(ROOT.parent / "integers/run.sb"),
    }


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--ailang", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    if not args.ailang.is_absolute() or not args.scratch.is_absolute():
        raise ValueError("absolute paths required")
    report = collect(args.ailang, args.scratch)
    sys.stdout.write(
        json.dumps(report, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
        + "\n"
    )
    cases = report["cases"]
    return int(
        cases["std/json"]["classification"] != "available"
        or cases["std/jsonschema"]["classification"] == "other_failure"
    )


if __name__ == "__main__":
    sys.exit(main())
