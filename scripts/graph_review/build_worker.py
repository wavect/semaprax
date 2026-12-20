"""Build the Unix preview driver from one offline Cargo invocation."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CRATES = ("semaprax", "serde", "serde_json", "sha2")


def digest(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def artifacts(lines, target):
    found = {}
    finished = False
    for raw in lines:
        item = json.loads(raw)
        if finished:
            raise ValueError("unexpected record after build")
        if item["reason"] == "build-finished":
            if item["success"] is not True:
                raise ValueError("library build failed")
            finished = True
        if item["reason"] != "compiler-artifact" or "lib" not in item["target"]["kind"]:
            continue
        name = item["target"]["name"]
        if name not in CRATES:
            continue
        paths = [Path(v) for v in item["filenames"] if v.endswith(".rlib")]
        if name in found or len(paths) != 1:
            raise ValueError("ambiguous artifact for " + name)
        path = paths[0]
        expected = target / "debug"
        if name != "semaprax":
            expected = expected / "deps"
        if (
            not path.is_absolute()
            or path.parent != expected
            or not path.is_file()
            or path.is_symlink()
            or not (
                path.name == "lib" + name + ".rlib"
                or path.name.startswith("lib" + name + "-")
            )
        ):
            raise ValueError("unexpected artifact for " + name)
        found[name] = path
    if not finished or set(found) != set(CRATES):
        raise ValueError("incomplete Cargo artifact inventory")
    return found


def build(output):
    if (
        os.name != "posix"
        or not output.is_absolute()
        or not output.parent.is_dir()
        or output.exists()
        or output.is_symlink()
    ):
        raise ValueError(
            "choose a new absolute output path in a private Unix directory"
        )
    target = Path(
        os.environ.get("CARGO_TARGET_DIR", ROOT / "target" / "preview-worker")
    ).resolve()
    if not target.is_relative_to((ROOT / "target").resolve()):
        raise ValueError("use a target under this worktree")
    rust = ["-Cpanic=abort", "-Ccodegen-units=512"]
    cmd = [
        "cargo",
        "rustc",
        "--locked",
        "--offline",
        "--jobs",
        "1",
        "--lib",
        "-p",
        "semaprax",
        "--message-format=json",
        "--target-dir",
        str(target),
        "--",
        *rust,
    ]
    with tempfile.TemporaryFile(dir=output.parent) as records:
        subprocess.run(cmd, cwd=ROOT, check=True, stdout=records)
        records.seek(0)
        files = artifacts(records, target)
    inputs = dict(files, worker=HERE / "preview_worker.rs")

    def pins():
        return {key: digest(p) for key, p in inputs.items()}

    identities = pins()
    with tempfile.TemporaryDirectory(dir=output.parent) as directory:
        staged = Path(directory) / "preview-worker"
        cmd = [
            "rustc",
            "--edition=2021",
            "-Cpanic=abort",
            "-Cstrip=symbols",
            "-Dwarnings",
            "-L",
            "dependency=" + str(target / "debug/deps"),
        ]
        for name in CRATES:
            cmd.extend(["--extern", name + "=" + str(files[name])])
        subprocess.run(
            [*cmd, "scripts/graph_review/preview_worker.rs", "-o", staged],
            cwd=ROOT,
            check=True,
        )
        if pins() != identities:
            raise ValueError("build input drift")
        os.link(staged, output)
    return dict(
        compiler=digest(output),
        library=str(files["semaprax"]),
        inputs=identities,
        flags=rust,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(build(args.output), sort_keys=True))
