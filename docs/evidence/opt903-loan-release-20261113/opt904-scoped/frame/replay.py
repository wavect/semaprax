#!/usr/bin/env python3
"""Replay the original #904 frame inverse with the full physical source readers."""

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import signal
import subprocess
import time


HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("arm_custody", HERE.parent / "custody" / "replay.py")
custody = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(custody)
replay = custody.replay
SELECTOR = "whole_immediate_production_frame_dispatch_helper_and_invoice_restore_and_refuse_drift"
SUCCESS = "PASSED original frame/dispatch whole-source inverse selector"


def source_regions(repo, recorded):
    path = HERE / "source-owners.json"
    replay.require(replay.sha256(path) == recorded["source_owners_sha256"], "owner inventory drift")
    owners = json.loads(path.read_bytes())
    for name, digest in owners["physical_readers"].items():
        replay.require(replay.sha256(repo / name) == digest, f"physical reader drift: {name}")
    arm_inventory = custody.load("source-owners.json")
    declared = "src/source_reflows/declared_history_inputs.rs"
    replay.require(arm_inventory[declared]["unmodified"], "expected a physical declared-history reader")
    arm_inventory[declared]["source_sha256"] = owners["physical_readers"][declared]
    arm_regions = custody.source_regions(repo, arm_inventory)

    def region(name, start, end):
        info = owners["entry_regions"][name]
        source = repo / name
        replay.require(replay.sha256(source) == info["source_sha256"], f"source drift: {name}")
        raw = source.read_bytes()
        replay.require(raw.count(start) == raw.count(end) == 1, f"ambiguous region: {name}")
        first = raw.index(start)
        region_bytes = raw[first:raw.index(end, first)]
        digest = hashlib.sha256(region_bytes).hexdigest()
        replay.require(digest == info["region_sha256"], f"region drift: {name}")
        return region_bytes.decode()

    join = region(
        "src/hir/validation/lexical_exit/lexical_join.rs",
        b'#[cfg(test)]\n#[path = "../../../workspace_graph/',
        b"\n#[cfg(test)]\nmod tests",
    )
    selector = region(
        "src/hir/validation/lexical_exit.rs",
        f"    fn {SELECTOR}() {{".encode(),
        b"    #[test]\n    fn invocation_reuse_unwinds_live_scopes_and_witness_before_publication_drop",
    )
    return arm_regions, join, selector


def stage_sources(repo, scratch, regions):
    arm_regions, join, selector = regions
    custody.stage_sources(repo, scratch, arm_regions)
    stage = scratch / "stage"

    def create(name, text):
        relative = Path(name)
        path = replay.open_stage_parent(stage, relative) / relative.name
        with path.open("x") as stream:
            stream.write(text)
        return path

    def path_attribute(root, name):
        return f"#[path = {json.dumps(str(root / name))}]"

    replay.require(join.count("#[cfg(test)]\n") == 2, "expected two test-only entry declarations")
    join_file = "src/hir/validation/lexical_exit/opt904_frame_join.rs"
    create(join_file, join.replace("#[cfg(test)]\n", ""))
    selector_file = "src/hir/validation/opt904_original_frame_test.rs"
    create(
        selector_file,
        "use super::frame_reuse;\n"
        + selector.replace(f"    fn {SELECTOR}", f"    pub(super) fn {SELECTOR}", 1),
    )
    return create(
        "src/opt904_frame_main.rs",
        f"""
{path_attribute(stage, 'src/digest_hex_scoped.rs')} mod digest_hex;
mod source_reflows {{
    {path_attribute(stage, 'src/source_reflows/ci_inputs_scoped.rs')} mod ci_inputs;
    {arm_regions['src/source_reflows.rs'][0]}
    pub(crate) use crate::source_reflows_merge::main_e177_final_inputs::declared_history_inputs;
}}
mod source_reflows_merge {{
    {path_attribute(stage, 'src/source_reflows_merge/main44_custody_scoped.rs')} mod main44_custody;
    pub(crate) use main44_custody::Fixture as Main44Fixture;
    use main_e177_final_inputs::declared_history_inputs::digest as source_sha;
    {path_attribute(repo, 'src/source_reflows_merge/main_e177_final_inputs.rs')} pub(crate) mod main_e177_final_inputs;
    {path_attribute(repo, 'src/source_reflows_merge/next_big_batch_inputs.rs')} mod next_big_batch_inputs;
}}
mod hir {{
    pub(super) mod validation {{
        mod frame_reuse {{
            {path_attribute(repo, 'src/hir/validation/frame_reuse/source_inverse.rs')} pub(super) mod source_inverse;
        }}
        mod lexical_exit {{
            {path_attribute(stage, join_file)} pub(super) mod lexical_join;
        }}
        {path_attribute(stage, selector_file)} mod original_test;
        pub(crate) fn run() {{
            original_test::{SELECTOR}();
        }}
    }}
}}
fn main() {{
    hir::validation::run();
    println!("{SUCCESS}");
}}
""",
    )


def bounded(command, repo, env, log, max_rss_mib, timeout):
    start = time.monotonic()
    with log.open("xb") as stream:
        process = subprocess.Popen(
            ["/usr/bin/time", "-l", *command], cwd=repo, env=env,
            stdout=stream, stderr=subprocess.STDOUT, start_new_session=True,
        )
        try:
            while process.poll() is None:
                rows = subprocess.check_output(["ps", "-axo", "pgid=,rss="], text=True).splitlines()
                rss_kib = sum(
                    int(rss) for pgid, rss in (row.split() for row in rows) if int(pgid) == process.pid
                )
                replay.require(rss_kib <= max_rss_mib * 1024, f"process group exceeded {max_rss_mib} MiB RSS")
                replay.require(time.monotonic() - start <= timeout, f"process group exceeded {timeout} seconds")
                time.sleep(0.10)
        finally:
            if process.poll() is None:
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            status = process.wait()
    replay.require(status == 0, f"bounded invocation failed: {log}")


def build(mode, compiler, deps, repo, scratch, source, recorded):
    info = subprocess.check_output([compiler, "--version", "--verbose"], text=True).splitlines()
    replay.require(f"commit-hash: {recorded['rustc_commit']}" in info, "unexpected Rust compiler commit")
    replay.require(f"host: {recorded['host']}" in info, "unexpected Rust compiler host")
    env = dict(os.environ, TMPDIR=str(scratch), CARGO_MANIFEST_DIR=str(repo))
    command = [
        compiler, "--edition=2021", "-C", "debuginfo=0", "-C", "strip=debuginfo",
        "--deny=unsafe_code", "--allow=dead_code", "-L", f"dependency={deps}",
    ]
    for name, binding in recorded["externs"].items():
        artifact = deps / binding["filename"]
        replay.require(replay.sha256(artifact) == binding["sha256"], f"dependency drift: {artifact}")
        command.extend(("--extern", f"{name}={artifact}"))
    output = scratch / ("runner" if mode == "link" else "runner.rmeta")
    command.extend((str(source), f"--emit={mode}", "-o", str(output)))
    bounded(command, repo, env, scratch / f"{mode}.log", max_rss_mib=2560, timeout=90)


def run(repo, scratch, recorded):
    binary = scratch / "runner"
    log = scratch / "run.log"
    env = dict(os.environ, TMPDIR=str(scratch))
    bounded([str(binary)], repo, env, log, max_rss_mib=2048, timeout=180)
    replay.require(log.read_text().splitlines()[:1] == [SUCCESS], "original frame selector did not finish")
    result = {
        "selector": recorded["selector"],
        "status": 0,
        "binary_sha256": replay.sha256(binary),
        "runtime_log_sha256": replay.sha256(log),
    }
    (scratch / "replay-receipt.json").write_text(json.dumps(result, indent=2) + "\n")
    print(SUCCESS)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("verify", "prepare", "metadata", "link", "run"))
    parser.add_argument("--repo", type=Path, default=HERE.parents[4])
    parser.add_argument("--scratch", type=Path)
    parser.add_argument("--deps", type=Path)
    parser.add_argument("--rustc", default="rustc")
    args = parser.parse_args()
    repo = args.repo.resolve()
    recorded = json.loads((HERE / "receipt.json").read_bytes())
    regions = source_regions(repo, recorded)
    if args.mode == "verify":
        print("Verified the original frame selector, ingress regions, and physical reader bindings.")
        return
    if args.scratch is None:
        parser.error("--scratch is required outside verify mode")
    if args.mode in {"metadata", "link"} and args.deps is None:
        parser.error("--deps is required to compile")
    scratch = args.scratch.resolve()
    scratch.mkdir(mode=0o700, exist_ok=True)
    if args.mode == "run":
        run(repo, scratch, recorded)
        return
    source = stage_sources(repo, scratch, regions)
    if args.mode == "prepare":
        print(source)
    else:
        build(args.mode, args.rustc, args.deps.resolve(), repo, scratch, source, recorded)


if __name__ == "__main__":
    main()
