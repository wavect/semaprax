#!/usr/bin/env python3
"""Replay the scoped #904 owning tests with an existing dev Rust dependency set."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys


HERE = Path(__file__).resolve().parent
ALIAS = "opt904_scope"
RUST_COMMIT = "88d9e12ae178fab0fb5cc050a94da85685d449ea"
SOURCE_INCLUDE = re.compile(r'(include_(?:bytes|str)!\(\s*)"([^"\n]*?)"(\s*\))')
CALLS64 = "5c73ba5f6ff61f92bca916bf88899327b9bd86bf601ca481ef858447b62b2ace"
CALLS64_TEST = "complete_public_caller_reports_real_backing_replacement_bill_and_drop_for_matched_sources"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def load(name):
    return json.loads((HERE / name).read_bytes())


def verified_sources(repo):
    bound = load("bound-sources.json")
    immutable = load("stage-proof.json")["immutable_reference_owners"]
    for name, digest in {**bound, **immutable}.items():
        require(sha256(repo / name) == digest, f"source drift: {name}")
    with (HERE / "historic-selectors.tsv").open() as stream:
        historical = list(csv.DictReader(stream, delimiter="\t"))
    require(len(historical) == 17, "incomplete historical selector inventory")
    for test in historical:
        require(sha256(repo / test["path"]) == test["file_sha256"], f"test source drift: {test['path']}")
    return bound, historical


def apply_edits(original, edits, name):
    lines = original.splitlines(keepends=True)
    for edit in reversed(edits):
        begin = edit["line"] - 1
        end = begin + len(edit["before"].splitlines(keepends=True))
        require("".join(lines[begin:end]) == edit["before"], f"edit input drift: {name}:{begin + 1}")
        lines[begin:end] = edit["after"].splitlines(keepends=True)
    return "".join(lines)


def open_stage_parent(stage, relative):
    current = stage
    for part in relative.parts[:-1]:
        current /= part
        if current.is_symlink():
            original = current.resolve()
            current.unlink()
            current.mkdir()
            for entry in original.iterdir():
                (current / entry.name).symlink_to(entry)
    return current


def apply_stage(repo, stage, scope):
    edits = load(scope + "stage-edits.json")
    bound = load(scope + "bound-sources.json")
    require(edits.keys() == bound.keys(), "staged paths differ from the bound inventory")
    for name, operations in edits.items():
        relative = Path(name)
        path = repo / relative
        require(sha256(path) == bound[name], f"source drift: {name}")
        original = (stage / relative).read_text()
        updated = apply_edits(original, operations, name)
        # A custody reader must continue reading the full original bytes when
        # its neighbouring Rust module lives in the instrumentation overlay.
        updated = SOURCE_INCLUDE.sub(
            lambda match: match[1] + json.dumps(str((path.parent / match[2]).resolve())) + match[3],
            updated,
        )
        new = open_stage_parent(stage, relative) / relative.name
        new.unlink()
        new.write_text(updated)


def stage_sources(repo, scratch, scope):
    stage = scratch / "stage"
    stage.mkdir()
    for entry in repo.iterdir():
        if entry.name not in {".git", "target"}:
            (stage / entry.name).symlink_to(entry)
    apply_stage(repo, stage, "")
    if scope:
        apply_stage(repo, stage, scope)
    return stage / "src/lib.rs"


def compiler_base(cargo_log, repo, scratch):
    def is_library_call(line):
        return "Running `" in line and "rustc --crate-name semaprax " in line and "--crate-type lib" in line

    invocations = [line for line in cargo_log.read_text().splitlines() if is_library_call(line)]
    require(invocations, "Cargo log contains no ordinary semaprax library compilation")
    line = invocations[-1]
    original = shlex.split(line[line.index("`") + 1:line.rindex("`")])
    tool_index = original.index("--crate-name") - 1
    compiler = original[tool_index]
    compiler_info = subprocess.check_output([compiler, "--version", "--verbose"], text=True)
    require(f"commit-hash: {RUST_COMMIT}\n" in compiler_info, "expected the recorded Rust 1.98.0 commit")
    require("host: aarch64-apple-darwin\n" in compiler_info, "expected the recorded arm64 macOS host")
    env = os.environ.copy()
    env.update(entry.split("=", 1) for entry in original[:tool_index])
    env["TMPDIR"] = str(scratch)
    env["CARGO_MANIFEST_DIR"] = str(repo)
    env["CARGO_MANIFEST_PATH"] = str(repo / "Cargo.toml")
    return compiler, original[tool_index + 1:], env


def compiler_args(options, source, output, mode):
    compiled = []
    arguments = iter(options)
    for arg in arguments:
        if arg in {"--out-dir", "--print", "--error-format"}:
            next(arguments)
        elif arg in {"--crate-type", "--crate-name"}:
            next(arguments)
            compiled.extend((arg, "bin" if arg == "--crate-type" else "semaprax_opt904_scope"))
        elif arg == "-C":
            flag = next(arguments)
            if not flag.startswith(("extra-filename=", "metadata=")):
                compiled.extend((arg, flag))
        elif arg == "src/lib.rs":
            compiled.append(str(source))
        elif arg == "--extern":
            value = next(arguments)
            if mode == "link" and value.endswith(".rmeta"):
                name, location = value.split("=", 1)
                archive = Path(location).with_suffix(".rlib")
                require(archive.is_file(), f"missing existing native dependency: {archive}")
                value = f"{name}={archive}"
            compiled.extend((arg, value))
        elif not arg.startswith(("--emit=", "--error-format=", "--json=")):
            compiled.append(arg)
    require(str(source) in compiled, "Cargo capture did not compile the root library")
    require("--test" not in compiled, "expected a production library capture")
    configs = {compiled[index + 1] for index, value in enumerate(compiled) if value == "--cfg"}
    require("test" not in configs, "global test configuration is outside this scope")
    require({value for value in configs if value.startswith("feature=")} == {'feature="default"'},
            "expected the default feature set")
    compiled.extend(("--cfg", ALIAS, "--check-cfg", f"cfg({ALIAS})", f"--emit={mode}", "-o", str(output)))
    return compiled


def calls64_receipt(lines):
    reference = None
    for line in lines:
        if line.startswith("validation reference max_receivers="):
            reference = line
        if not line.startswith("OPT904_JSON "):
            continue
        primary = json.loads(line.removeprefix("OPT904_JSON "))
        if primary["source_sha256"] != CALLS64:
            continue
        reference_checks = (
            "max_receivers=8", "success=true", "allowance: 268435456", "started: 8",
            "completed: 8", "first_refusal: None", "first_work_refusal: None", "physical_failure: None",
        )
        require(reference and all(check in reference for check in reference_checks), "incomplete calls64 reference")
        require(primary["source_bytes"] == 392 and primary["complete"] is True, "incomplete calls64 primary")
        require(primary["paid"] <= 64 << 20 and primary["overflow"] is False, "calls64 primary exceeded its cap")
        require(
            primary["live"] == 0 and primary["allocated"] == primary["freed"] and primary["invalid"] is False,
            "calls64 allocations did not close",
        )
        fields = ("allowance", "charged", "started", "completed", "calls", "work_allowance", "work", "work_calls")
        return {
            "primary": primary,
            "reference": {key: int(re.search(rf"\b{key}: (\d+)", reference)[1]) for key in fields},
        }
    raise ValueError("no complete calls64 input in receipt")


def run(scratch, binary, historical, repo, scope):
    selected = set((HERE / (scope + "selected-runtime.txt")).read_text().splitlines())
    output = scratch / "runtime-results"
    output.mkdir()
    records = []
    for test in historical:
        selector = test["fully_qualified_selector"]
        label = selector.rsplit("::", 1)[1]
        if label not in selected:
            continue
        log = output / f"{label}.log"
        with log.open("wb") as stream:
            status = subprocess.run(
                [binary, label], stdout=stream, stderr=subprocess.STDOUT,
                cwd=repo, env={**os.environ, "TMPDIR": str(scratch)},
            ).returncode
        print(f"{status} {selector}", flush=True)
        records.append({"selector": selector, "status": status, "log": log.name, "sha256": sha256(log)})
    require(len(records) == len(selected) == (4 if scope else 11), "incomplete scoped selector inventory")
    result = {"runtime_binary_sha256": sha256(binary), "results": records}
    (output / "replay-receipt.json").write_text(json.dumps(result, indent=2) + "\n")
    require(all(row["status"] == 0 for row in records), f"scoped tests failed: {output}")
    if not scope:
        receipt = calls64_receipt((output / f"{CALLS64_TEST}.log").read_text().splitlines())
        (output / "calls64-paired-receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("verify", "prepare", "metadata", "link", "run"))
    parser.add_argument("--suite", choices=("financed", "semantic"), default="financed")
    parser.add_argument("--repo", type=Path, default=HERE.parents[3])
    parser.add_argument("--scratch", type=Path, help="directory on the project's external storage")
    parser.add_argument("--cargo-log", type=Path, help="production Cargo -vv lib build log with existing dependencies")
    args = parser.parse_args()
    repo = args.repo.resolve()
    _, historical = verified_sources(repo)
    scope = "semantic/" if args.suite == "semantic" else ""
    if args.mode == "verify":
        saved = HERE / "runtime-results"
        receipt = calls64_receipt((saved / "calls64-paired-excerpt.txt").read_text().splitlines())
        require(receipt == load("runtime-results/calls64-paired-receipt.json"), "saved calls64 receipt mismatch")
        require(
            sha256(HERE / "bound-sources.json") == load("runtime-results/receipt.json")["source_bindings_sha256"],
            "saved scope inventory mismatch",
        )
        semantic = load("semantic/receipt.json")
        labels = {row["selector"].rsplit("::", 1)[1] for row in semantic["cases"] if row["status"] == 0}
        require(labels == set((HERE / "semantic/selected-runtime.txt").read_text().splitlines())
                and len(labels) == 4, "saved semantic selector receipt mismatch")
        for name, digest in load("semantic/bound-sources.json").items():
            require(sha256(repo / name) == digest, f"semantic source drift: {name}")
        print("Verified the 17 owning selectors, both scoped source inventories and the saved receipts.")
        return
    if args.scratch is None:
        parser.error("--scratch is required outside verify mode")
    scratch = args.scratch.resolve()
    scratch.mkdir(mode=0o700, exist_ok=True)
    if args.mode == "run":
        run(scratch, scratch / "runner", historical, repo, scope)
        return
    if args.mode != "prepare" and args.cargo_log is None:
        parser.error("--cargo-log is required to compile")
    source = stage_sources(repo, scratch, scope)
    if args.mode == "prepare":
        print(source)
        return
    rustc, options, env = compiler_base(args.cargo_log, repo, scratch)
    output = scratch / ("runner" if args.mode == "link" else "scope.rmeta")
    command = [rustc, *compiler_args(options, source, output, args.mode)]
    with (scratch / f"{args.mode}.log").open("wb") as log:
        subprocess.run(command, cwd=repo, env=env, stdout=log, stderr=subprocess.STDOUT, check=True)
    print(output)


if __name__ == "__main__":
    sys.exit(main())
