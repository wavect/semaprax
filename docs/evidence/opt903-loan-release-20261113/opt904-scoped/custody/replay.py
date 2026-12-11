#!/usr/bin/env python3
"""Replay the exact arm-context inverse through its original physical readers."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess


HERE = Path(__file__).resolve().parent
REPLAY_PATH = HERE.parent / "replay.py"
SPEC = importlib.util.spec_from_file_location("scoped_replay", REPLAY_PATH)
replay = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(replay)
SUCCESS = "PASSED original arm-context whole-source inverse selector"


def load(name):
    return json.loads((HERE / name).read_bytes())


def source_regions(repo, inventory):
    selected = {}
    for name, binding in inventory.items():
        path = repo / name
        replay.require(replay.sha256(path) == binding["source_sha256"], f"source drift: {name}")
        if binding.get("unmodified"):
            continue
        lines = path.read_bytes().splitlines(keepends=True)
        regions = []
        for region in binding["regions"]:
            value = b"".join(lines[region["first_line"] - 1:region["last_line"]])
            replay.require(
                len(value) == region["bytes"] and hashlib.sha256(value).hexdigest() == region["sha256"],
                f"source region drift: {name}:{region['first_line']}",
            )
            regions.append(value.decode())
        selected[name] = regions
    return selected


def stage_sources(repo, scratch, regions):
    stage = scratch / "stage"
    stage.mkdir()
    for entry in repo.iterdir():
        if entry.name not in {".git", "target"}:
            (stage / entry.name).symlink_to(entry)

    def create(name, text):
        relative = Path(name)
        path = replay.open_stage_parent(stage, relative) / relative.name
        with path.open("x") as stream:
            stream.write(text)

    merge = "src/source_reflows_merge"
    ci = "src/source_reflows"
    create(merge + "/main44_custody_scoped.rs", "".join(regions[merge + "/main44_custody.rs"]))
    create("src/source_reflows_merge_scoped.rs", """
#[path = "source_reflows_merge/main_e177_history_scoped.rs"]
mod main_e177_final_inputs;
use main_e177_final_inputs::declared_history_inputs::digest as source_sha;
#[path = "source_reflows_merge/main44_custody_scoped.rs"]
mod main44_custody;
pub(crate) use main44_custody::Fixture as Main44Fixture;
""")
    create(merge + "/main_e177_history_scoped.rs", regions[merge + "/main_e177_final_inputs.rs"][0])
    create(ci + "/ci_inputs_current_epoch_scoped.rs",
           "use serde_json::Value;\n" + "\n".join(regions[ci + "/ci_inputs_current_epoch.rs"]))
    create(ci + "/ci_inputs_successor_scoped.rs",
           "use super::*;\n" + regions[ci + "/ci_inputs/successor_fronts.rs"][0])
    create(ci + "/ci_inputs_scoped.rs", """
use sha2::{Digest, Sha256};
use std::borrow::Cow;
#[path = "../workspace_graph/identity_resolution/base/cache_billing/main7f8_reader.rs"]
mod reader;
#[path = "ci_inputs_current_epoch_scoped.rs"]
mod current_source_epoch;
#[path = "ci_inputs_successor_scoped.rs"]
mod successor_fronts;
pub(super) use successor_fronts::batch_913_entry;
""" + "".join(regions[ci + "/ci_inputs.rs"]))
    create("src/source_reflows_scoped.rs", """
#[path = "source_reflows/ci_inputs_scoped.rs"]
mod ci_inputs;
""" + regions["src/source_reflows.rs"][0])
    arm = "src/hir/validation/lexical_exit/arm_context"
    test_body, prior = regions[arm + "_tests.rs"]
    create(arm + "_custody_scoped.rs", prior + "\npub(crate) " + test_body)
    create("src/digest_hex_scoped.rs", regions["src/digest_hex.rs"][0])
    create("src/custody_main.rs", """
#[path = "digest_hex_scoped.rs"]
mod digest_hex;
#[path = "source_reflows_scoped.rs"]
mod source_reflows;
#[path = "source_reflows_merge_scoped.rs"]
mod source_reflows_merge;
#[path = "hir/validation/lexical_exit/arm_context_custody_scoped.rs"]
mod arm;
fn main() {
    arm::complete_context_source_inverses_reject_drift_and_keep_whole_previous_owners();
    println!("PASSED original arm-context whole-source inverse selector");
}
""")
    return stage / "src/custody_main.rs"


def link(capture, repo, scratch, source):
    compiler, options, env = replay.compiler_base(capture, repo, scratch)
    command = [compiler, "--edition=2021", "-C", "debuginfo=0", "-C", "strip=debuginfo", "--deny=unsafe_code"]
    required = {"sha2", "libc", "serde_json"}
    arguments = iter(options)
    for arg in arguments:
        if arg == "--extern":
            name, location = next(arguments).split("=", 1)
            if name in required:
                artifact = Path(location).with_suffix(".rlib")
                replay.require(artifact.is_file(), f"missing existing native dependency: {artifact}")
                command.extend((arg, f"{name}={artifact}"))
                required.remove(name)
        elif arg == "-L":
            target = next(arguments)
            if target.startswith("dependency="):
                command.extend((arg, target))
    replay.require(not required, f"missing recorded dependencies: {sorted(required)}")
    command.extend((str(source), "-o", str(scratch / "runner")))
    with (scratch / "build.log").open("xb") as log:
        subprocess.run(command, cwd=repo, env=env, stdout=log, stderr=subprocess.STDOUT, check=True)


def run(scratch, repo, recorded):
    binary = scratch / "runner"
    log_path = scratch / "run.log"
    with log_path.open("xb") as log:
        status = subprocess.run([binary], cwd=repo, stdout=log, stderr=subprocess.STDOUT).returncode
    observed = log_path.read_text()
    replay.require(status == 0 and observed.splitlines()[-1:] == [SUCCESS], f"original selector failed: {log_path}")
    replay.require(
        recorded["negative_path_message"] in observed and observed.count("panicked at") == recorded["expected_caught_panics"],
        "expected the full original hostile-source rejection",
    )
    result = {
        "selector": recorded["selector"],
        "status": status,
        "binary_sha256": replay.sha256(binary),
        "runtime_log_sha256": replay.sha256(log_path),
    }
    (scratch / "replay-receipt.json").write_text(json.dumps(result, indent=2) + "\n")
    print(SUCCESS)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("verify", "prepare", "link", "run"))
    parser.add_argument("--repo", type=Path, default=HERE.parents[4])
    parser.add_argument("--scratch", type=Path)
    parser.add_argument("--cargo-log", type=Path)
    args = parser.parse_args()
    repo = args.repo.resolve()
    recorded = load("receipt.json")
    replay.require(
        replay.sha256(HERE / "source-owners.json") == recorded["source_owners_sha256"],
        "saved owner inventory mismatch",
    )
    regions = source_regions(repo, load("source-owners.json"))
    if args.mode == "verify":
        print("Verified the exact arm-context source regions and complete helper owners.")
        return
    if args.scratch is None:
        parser.error("--scratch is required outside verify mode")
    if args.mode == "link" and args.cargo_log is None:
        parser.error("--cargo-log is required to link")
    scratch = args.scratch.resolve()
    scratch.mkdir(mode=0o700, exist_ok=True)
    if args.mode == "run":
        run(scratch, repo, recorded)
        return
    source = stage_sources(repo, scratch, regions)
    if args.mode == "link":
        link(args.cargo_log, repo, scratch, source)
    else:
        print(source)


if __name__ == "__main__":
    main()
