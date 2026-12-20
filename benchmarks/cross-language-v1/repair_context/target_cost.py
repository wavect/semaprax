"""Compare one public Project target inventory with individual matrix decisions."""

import argparse
from pathlib import Path
import tempfile

from common import (
    CheckedFailure,
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    compiler_identity,
    dumps,
    run,
    sha256,
    strict_json,
)

EXAMPLE = Path(__file__).resolve().parents[3] / "examples/calculator-project"
FAMILIES = {
    "native": "native64",
    "web": "wasm32",
    "wasm": "wasm32",
    "npm": "wasm32",
    "oci": "wasm32",
}
TABLES = """schema = "semaprax.manifest.v1"

[package]
name = "calculator"
version = "0.1.0"

[modules]
entry = "calculator.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["calculator.tests"]

[exports]
web = ["calculator.add", "calculator.divide", "calculator.is-negative", "calculator.multiply", "calculator.not", "calculator.subtract"]
"""


def require(condition):
    if not condition:
        raise CheckedFailure("target_replay", "invalid matrix response or revision")


def document(result, status):
    wire = result.stdout
    require(result.status == status and not result.stderr)
    require(len(wire) <= 4096 and wire.count(b"\n") == 1 and wire.endswith(b"\n"))
    doc = strict_json(wire, "target matrix")
    require(isinstance(doc, dict))
    return doc


def replay(result, revision, matrix, focus):
    rows = {}
    for name, family in FAMILIES.items():
        if focus is None or name == focus:
            rows[name] = [family, None if matrix is None or family in matrix else "SPX-J122"]
    require(rows and isinstance(revision, str) and revision)
    status = int(focus is not None and rows[focus][1] is not None)
    doc = document(result, status)
    wanted = {
        "schema": "semaprax.project-targets.v1",
        "scope": "manifest_only",
        "revision": revision,
        "matrix": matrix,
        "default": "web",
        "targets": rows,
    }
    require(dumps(doc) == dumps(wanted))
    return result.stdout


def measure(argv, root, counter):
    def cost(wires):
        return {
            "calls": len(wires),
            "bytes": sum(map(len, wires)),
            **(
                {enc: sum(counter.count(data, enc) for data in wires) for enc in PINNED_TOKENIZERS}
                if counter
                else {}
            ),
        }

    def query(*flags):
        return run([*argv, "check", ".", *flags], root, timeout=45, max_stdout=4096)

    (root / "src").mkdir()
    files = {
        f"src/{name}.spx": (EXAMPLE / f"src/{name}.spx").read_bytes()
        for name in ("app", "core", "tests")
    }
    for path, data in files.items():
        (root / path).write_bytes(data)
    cases = []
    for matrix in (None, ["native64"], ["wasm32"], ["native64", "wasm32"]):
        manifest = TABLES
        if matrix:
            entries = ", ".join(f'"{item}"' for item in matrix)
            manifest += f"\n[targets]\nmatrix = [{entries}]\n"
        files["semaprax.toml"] = manifest.encode()
        (root / "semaprax.toml").write_bytes(files["semaprax.toml"])
        verified = document(query("--json"), 0)
        require(verified.get("status") == "verified" and verified.get("name") == "calculator")
        revision = verified.get("revision")
        all_targets = replay(query("--targets"), revision, matrix, None)
        focused = {
            key: replay(query("--targets", "--target", key), revision, matrix, key)
            for key in FAMILIES
        }
        require(all_targets == replay(query("--targets"), revision, matrix, None))
        require(all((root / name).read_bytes() == data for name, data in files.items()))
        cases.append(
            {
                "revision": revision,
                "matrix": matrix,
                "manifest": sha256(files["semaprax.toml"]),
                "inventory": cost([all_targets]),
                "individual": {k: cost([v]) for k, v in focused.items()},
                "all_individual": cost(list(focused.values())),
            }
        )
    return cases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--verify-bytes", action="store_true")
    args = parser.parse_args()
    argv = compiler_argv(args.semaprax)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        doc = {
            "schema": "semaprax.target-cost.v1",
            "compiler": compiler_identity(argv, root, 30),
            "tokenizers": {} if args.verify_bytes else PINNED_TOKENIZERS,
            "cases": measure(argv, root, None if args.verify_bytes else TokenCounter()),
        }
    print(dumps(doc).decode(), end="")


if __name__ == "__main__":
    main()
