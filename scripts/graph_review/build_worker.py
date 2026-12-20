"""Build the Unix preview driver from one offline Cargo invocation."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CRATES = ("semaprax", "serde", "serde_json", "sha2")


def digest(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


CLI_CRATES = CRATES + (
    "ed25519_dalek",
    "getrandom",
    "rustix",
    "same_file",
    "sigstore_verify",
)
PROBE = ROOT / "benchmarks/cross-language-v1/vera/recursion/good.spx"


def artifacts(lines, target, *, companions=False):
    crates = CLI_CRATES if companions else CRATES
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
        if name not in crates:
            continue
        # Cargo also builds getrandom 0.2 for transitive users. The CLI
        # consumes the directly pinned 0.4 release.
        if name == "getrandom" and not item["package_id"].endswith("#getrandom@0.4.3"):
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
    if not finished or set(found) != set(crates):
        raise ValueError("incomplete Cargo artifact inventory")
    return found


def library_flags(optimized):
    flags = ["-Cpanic=abort", "-Ccodegen-units=512"]
    if optimized:
        # Optimize each LLVM module separately, leaving rustc's MIR and
        # cross-unit optimization levels at their development defaults.
        # This is an opt-in profile for toolchains with LLVM's new pass manager.
        flags += [
            "-Cdebug-assertions=off",
            "-Coverflow-checks=on",
            "-Cpasses=default<O1>",
        ]
    return flags


def destinations(output, companions):
    names = {"worker": output}
    if companions:
        names.update(
            cli=output.parent / "semaprax", probe=output.parent / "first-graph"
        )
    if len({p.name.casefold() for p in names.values()}) != len(names) or any(
        p.exists() or p.is_symlink() for p in names.values()
    ):
        raise ValueError("choose distinct, new output paths")
    return names


def build(output, *, optimized=False, companions=False):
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
    outputs = destinations(output, companions)
    rust = library_flags(optimized)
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
        files = artifacts(records, target, companions=companions)
    inputs = dict(
        files,
        worker=HERE / "preview_worker.rs",
        builder=Path(__file__).resolve(),
        manifest=ROOT / "Cargo.toml",
        lock=ROOT / "Cargo.lock",
    )
    if companions:
        inputs.update(
            cli=ROOT / "src/main.rs",
            cli_driver=ROOT / "src/cli_driver.rs",
            probe=HERE / "first_graph.rs",
            fixture=PROBE,
        )

    def pins():
        return {key: digest(p) for key, p in inputs.items()}

    identities = pins()
    rustc = subprocess.check_output(["rustc", "-V"], cwd=ROOT, text=True).strip()
    with tempfile.TemporaryDirectory(dir=output.parent) as directory:
        staged = {k: Path(directory) / k for k in outputs}
        for name, path in staged.items():
            cmd = [
                "rustc",
                "--edition=2021",
                "-Cpanic=abort",
                "-Cstrip=symbols",
                "-Dwarnings",
                "-L",
                "dependency=" + str(target / "debug/deps"),
            ]
            env = os.environ.copy()
            if name == "cli":
                env.pop("SEMAPRAX_BUILD_COMMIT", None)
                package = tomllib.loads(inputs["manifest"].read_text())["package"]
                env.update(
                    CARGO_MANIFEST_DIR=str(ROOT),
                    CARGO_PKG_NAME=package["name"],
                    CARGO_PKG_VERSION=package["version"],
                )
                cmd.extend(["--crate-name", "semaprax", "--cfg", 'feature="default"'])
            for crate in CLI_CRATES if name == "cli" else CRATES:
                cmd.extend(["--extern", crate + "=" + str(files[crate])])
            subprocess.run(
                [*cmd, inputs[name].relative_to(ROOT), "-o", path],
                cwd=ROOT,
                env=env,
                check=True,
            )
        if pins() != identities:
            raise ValueError("build input drift")
        published = []
        try:
            for name, path in staged.items():
                os.link(path, outputs[name])
                published.append(name)
        except OSError:
            for name in published:
                dest = outputs[name]
                if (
                    not dest.is_symlink()
                    and dest.exists()
                    and dest.samefile(staged[name])
                ):
                    dest.unlink()
            raise
    return dict(
        compiler=digest(output),
        library=str(files["semaprax"]),
        inputs=identities,
        flags=rust,
        binaries={name: digest(path) for name, path in outputs.items()},
        rustc=rustc,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument(
        "--optimized",
        action="store_true",
        help="optimize the compiler library with overflow checks",
    )
    parser.add_argument(
        "--companions",
        action="store_true",
        help="also build a standard CLI and first-graph probe beside the worker",
    )
    args = parser.parse_args()
    print(
        json.dumps(
            build(args.output, optimized=args.optimized, companions=args.companions),
            sort_keys=True,
        )
    )
