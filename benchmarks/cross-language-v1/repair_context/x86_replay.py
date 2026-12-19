"""Check actual executable literals with Lean before running the nine fixed examples."""

import argparse
from pathlib import Path
import tempfile

from common import (
    CheckedFailure,
    compiler_argv,
    compiler_identity,
    dumps,
    file_sha256,
    run,
    run_ok,
    sha256,
    strict_json,
)
from exprc_pair import CASES, layouts
from x86_grammar import SOURCE, verify
from x86_image import link, validate
from x86_kernel import verify as prove


def require(condition, detail):
    if not condition:
        raise CheckedFailure("x86_replay", detail)


def reference():
    prior = SOURCE.parent / "linux-observations.json"
    old = strict_json(prior.read_bytes(), "source replay")["replay"]
    require(old["engine_observations"] == 27 and len(old["cases"]) == len(CASES) == 9, "inventory")
    for (name, source, value), record in zip(CASES, old["cases"], strict=True):
        require(
            (name, sha256(source), value) == (record["name"], record["source"], record["value"]),
            "source replay no longer matches",
        )
    return prior


def replay(argv, lean, root):
    prior = reference()
    translator = root / "translator"
    run_ok(
        [*argv, "build", str(SOURCE), "--target", "native", "-o", str(translator)], root, timeout=60
    )
    pairs = []
    for name, source, value in CASES:
        (root / "input.post").write_bytes(source)
        result = run([str(translator), "input.post"], root, timeout=5, max_stdout=512)
        require(verify(source, result), "expression refused")
        image = link(bytes.fromhex(result.stdout.decode("ascii")))
        validate(source, image)
        for alternate in layouts(source):
            (root / "input.post").write_bytes(alternate)
            again = run([str(translator), "input.post"], root, timeout=5, max_stdout=512)
            require(verify(alternate, again) and again.stdout == result.stdout, "layout drift")
        pairs.append((source, image))
    workspace = root / "model"
    workspace.mkdir()
    version = run_ok([str(lean), "--version"], root, timeout=15).decode().strip()
    require(version.startswith("Lean (version 4.34.0,"), "unexpected Lean toolchain")
    kernel = prove(lean, workspace, pairs)
    require(kernel["images"] == [sha256(img).split(":")[1] for _, img in pairs], "unproved image")
    records = []
    for (name, source, value), (original, image) in zip(CASES, pairs, strict=True):
        require(original == source, "case drift")
        executable = root / name
        with executable.open("xb") as out:
            out.write(image)
        executable.chmod(0o500)
        require(executable.read_bytes() == image, "image changed")
        result = run([str(executable)], root, timeout=5, max_stdout=8)
        require(
            (result.status, result.stdout, result.stderr)
            == (0, value.to_bytes(8, "little", signed=True), b""),
            f"{name} execution mismatch",
        )
        records.append(
            dict(
                name=name,
                source=sha256(source),
                image=sha256(image),
                size=len(image),
                stdout=result.stdout.hex(),
                exit=result.status,
                value=int.from_bytes(result.stdout, "little", signed=True),
            )
        )
    return {
        "schema": "semaprax.postfix-linux.v1",
        "compiler": compiler_identity(argv, root, 30),
        "translator_source": file_sha256(SOURCE),
        "translator": file_sha256(translator),
        "reference": file_sha256(prior),\n        "layout_checks": 2 * len(CASES),
        "lean": version,
        "modules": {
            name: file_sha256(workspace / name)
            for name in ("Model.lean", "X86.lean", "Linux.lean", "Cases.lean")
        },
        "kernel": kernel,
        "cases": records,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--lean", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        result = replay(compiler_argv(args.semaprax), args.lean.resolve(strict=True), Path(tmp))
        print(dumps(result).decode(), end="")


if __name__ == "__main__":
    main()
