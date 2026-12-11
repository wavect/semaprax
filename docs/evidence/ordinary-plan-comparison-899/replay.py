#!/usr/bin/env python3
"""Replay the scoped current #899 capture against an existing verbose Cargo build."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import tomllib

HERE = Path(__file__).resolve().parent
PACKET = Path("docs/evidence/opt903-loan-release-20261113/opt904-scoped")
HISTORY = "src/cleanup_plan/replay/ordinary_plan_history"
OWNER = HISTORY + "/comparison_owner"
SELECTOR = "shared_identity_replay_opt_in_capture_reports_actual_k_banks_and_complete_teardown"
BINDING = "9bfd857d505472493dc846ca8f0e34f976a0251933348f3fee003d1b75b9a796"

def activate(source):
    return source.replace("#[cfg(test)]", "#[cfg(any(test,plan_scope))]").replace(
        "#[cfg(not(test))]", "#[cfg(not(any(test,plan_scope)))]")

def prepare(repo, scratch, tools):
    stage = scratch / "stage"
    stage.mkdir()
    for entry in repo.iterdir():
        if entry.name not in {".git", "target"}:
            (stage / entry.name).symlink_to(entry)

    def read(name):
        return (stage / name).read_text()

    def put(name, source):
        path = tools["open_stage_parent"](stage, Path(name)) / Path(name).name
        path.unlink(missing_ok=True)
        path.write_text(source)

    # Reuse the independently funded Oracle and its complete supporting paths.
    # Omit the #904 HIR observation, test registration and command entry point.
    edits = json.loads((repo / PACKET / "stage-edits.json").read_bytes())
    for name, changes in edits.items():
        if name in {"src/lib.rs", "src/hir.rs", OWNER + ".rs"} or name.startswith("src/hir/validation"):
            continue
        source = read(name)
        if name == "src/hir/ids.rs":
            # The same two reexports moved in the current source.
            for change, marker in zip(changes, ("mod metered_owner;", "pub(crate) use metered_owner::general_matches"), strict=True):
                anchor = "#[cfg(test)]\n" + marker
                if source.count(anchor) != 1:
                    raise ValueError(f"source drift: {anchor}")
                change["line"] = source[:source.index(anchor)].count("\n") + 1
        put(name, tools["apply_edits"](source, changes, name).replace("opt904_scope", "plan_scope"))

    for name, child in (("src/cleanup_plan.rs", "replay"), ("src/cleanup_plan/replay.rs", "ordinary_plan_history")):
        put(name, read(name).replace(f"\nmod {child};", f"\npub(crate) mod {child};"))
    name = "src/cleanup_plan/replay/allocation.rs"
    put(name, read(name).replace("#[cfg(test)]\n    pub(super) fn unobserved", "#[cfg(plan_scope)]\n    pub(super) fn unobserved"))
    name = "src/cleanup_plan/replay/skeleton_work/enumerated_prefix.rs"
    source = read(name)
    start = source.index("#[cfg(test)]\nthread_local! {\n    static ORIGINAL")
    end = source.index("#[cfg(test)]\npub(in crate::cleanup_plan::replay) fn old_sequence", start)
    put(name, source[:start] + activate(source[start:end]) + source[end:])

    source = read(HISTORY + ".rs").replace("#[cfg(test)]\nmod frontiers;", "mod frontiers;")
    source = source.replace("#[cfg(test)]\nmod tests;", '#[path="ordinary_plan_history/scope_program.rs"] mod tests;')
    put(HISTORY + ".rs", activate(source.replace("\nmod comparison_owner;", "\npub(crate) mod comparison_owner;")))
    source = read(HISTORY + "/tests.rs")
    put(HISTORY + "/scope_program.rs", "use super::*;\n" + source[source.index("pub(super) fn program("):source.index("\nfn budget")])
    name = HISTORY + "/frontiers.rs"
    put(name, read(name).replace("pub(super) fn before_preparation(", "#[cfg(test)]\npub(super) fn before_preparation("))
    name = HISTORY + "/before_hir_compare.rs"
    put(name, activate(read(name)))

    source = read(OWNER + ".rs").replace("#[cfg(test)]\nmod before_identity_prefix;", "mod before_identity_prefix;")
    source = source.replace("#[cfg(test)]\npub(super) mod pair_scope_census;", "pub(super) mod pair_scope_census;")
    head, tail = source.split("#[derive(Clone, Copy)]", 1)
    tail = tail.replace("#[cfg(test)]\nmod tests;", '#[path="comparison_owner/scope_fixture.rs"] pub(crate) mod tests;')
    tail = activate(tail).replace("#[cfg(any(test,plan_scope))]\nfn reachable_stage(", "#[cfg(test)]\nfn reachable_stage(")
    put(OWNER + ".rs", head + "#[derive(Clone, Copy)]" + tail)
    modules = ("lexical_cursor", "final_affine", "paired_value", "shared_prefix", "certified_heads",
               "before_identity_prefix", "lexical_cursor_before_identity", "paired_value_before_identity")
    for child in modules:
        name = f"{OWNER}/{child}.rs"
        # Exclude unrelated historical test modules from the private executable.
        test_module = r"#\[cfg\(test\)\](?=\s*(?:#\[[^\n]*\]\s*)*(?:pub\([^)]*\) )?mod )"
        source = re.sub(test_module, "#[cfg(test /* unrelated module */)]", read(name))
        before_countdown = '#[allow(dead_code, unused_imports, unused_macros, reason = "complete independently executable immediate countdown predecessor")]'
        source = source.replace("#[cfg(test /* unrelated module */)]\n" + before_countdown, "#[cfg(plan_scope)]\n" + before_countdown)
        put(name, activate(source))
    name = OWNER + "/certified_heads/before_countdown.rs"
    put(name, activate(read(name)))

    source = read(OWNER + "/tests.rs")
    fixture = source[:source.index("fn observe(")] + source[source.index("fn balanced("):source.index("fn expected(")]
    put(OWNER + "/scope_fixture.rs", fixture.replace("mod source_format;", "").replace("mod tail_source;", "")
        + '\n#[path="scope_capture.rs"] pub(crate) mod selected;')
    source = read(OWNER + "/shared_prefix_tests.rs")
    if hashlib.sha256(source.encode()).hexdigest() != BINDING:
        raise ValueError("the measured selector source changed")
    helpers = source[source.index("fn observation("):source.index("fn swaps(")]
    first = source.index("fn " + SELECTOR + "()")
    selector = source[first:source.index("\n}", first) + 2]
    # The first execution retains every byte of the selector body. A second
    # identical capture prints metrics only after its original assertions.
    repeat = selector.replace("fn " + SELECTOR, "fn supplemental_receipt", 1)
    repeat = repeat[:-2] + REPORT + '\n}'
    put(OWNER + "/scope_capture.rs", "use super::*;\n" + helpers + "\npub(crate) " + selector + "\npub(crate) " + repeat)
    path = "cleanup_plan::replay::ordinary_plan_history::comparison_owner::tests::selected::"
    source = read("src/lib.rs").replace("#[cfg(test)]\nmod test_allocation_observer;", "mod test_allocation_observer;")
    put("src/lib.rs", source + f'\nfn main(){{{path}{SELECTOR}();println!("original selector PASS");{path}supplemental_receipt();}}')
    # Bind every staged compilation unit and the intact independent census,
    # original source binding, allocation backends, profiler and Oracle.
    additional = (
        OWNER + "/pair_scope_census.rs", OWNER + "/shared_prefix_tests.rs",
        "src/test_allocation_observer.rs", "src/test_allocation_observer/backing.rs",
        "src/workflow_profile/plan_comparison.rs", "src/cleanup_plan/replay/allocation/oracle.rs",
        "src/cleanup_plan/replay/allocation/oracle/invocation.rs", "src/cleanup_plan/replay/allocation/oracle/diagnostic.rs",
    )
    inputs = set(map(Path, additional))
    for directory, _, filenames in os.walk(stage):
        for filename in filenames:
            file = Path(directory) / filename
            if not file.is_symlink():
                inputs.add(file.relative_to(stage))
    digest = hashlib.sha256()
    for relative in sorted(inputs):
        digest.update(str(relative).encode() + b"\0" + hashlib.sha256((stage / relative).read_bytes()).digest())
    if len(inputs) != 90 or digest.hexdigest() != "1048ee060a9ec97f777d79cabbda48339829ab2baea807ce2d33c1824a1c3705":
        raise ValueError(f"measured scope drift: {len(inputs)} inputs, SHA-256 {digest.hexdigest()}")
    print(f"verified {len(inputs)} scope inputs: {digest.hexdigest()}", flush=True)
    return stage

REPORT = """
    let r = current.row;
    let m = current.observed.0.1;
    println!("supplemental exact repeat started={} ended={} succeeded={} complete={} row_payer={} pairs={} rounds={} hits={} observations={} work={} captures={} probes={} empty_probes={} detectors={} replays={} probe_bytes={} detector_bytes={} replay_bytes={} builder_reserved={} requested={} freed={} peak={} live={} work_left={} skeleton_spent={}",
        report.counts.started,report.counts.ended,report.counts.succeeded,report.counts_complete && report.detail_complete && !report.overflow,
        r.payer,r.pairs,r.rounds,r.identity_hits,r.identity_observations,r.identity_work,r.identity_captures,r.identity_probes,r.identity_empty_probes,
        r.identity_detectors,r.identity_bodies,report.counts.admitted_bytes[Site::IdentityProbeAdmitted as usize],report.counts.admitted_bytes[Site::IdentityDetectorAdmitted as usize],
        report.counts.admitted_bytes[Site::IdentityReplayAdmitted as usize],current.observed.2,m.allocated,m.freed,m.highwater,m.live,current.observed.0.0.remaining,current.observed.0.0.skeleton_spent);
"""

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=HERE.parents[2], help="source checkout of the recorded revision")
    parser.add_argument("--scratch", required=True, type=Path, help="empty external build directory")
    parser.add_argument("--cargo-log", type=Path, help="link and run with an existing default-feature, verbose Cargo library build")
    args = parser.parse_args()
    scratch = args.scratch.resolve()
    scratch.mkdir(parents=True, exist_ok=True)
    repo = args.repo.resolve()
    tools = runpy.run_path(str(repo / PACKET / "replay.py"))
    stage = prepare(repo, scratch, tools)
    if not args.cargo_log:
        return
    compiler, options, env = tools["compiler_base"](args.cargo_log, repo, scratch)
    package = tomllib.loads((repo / "Cargo.toml").read_text())["package"]
    env.update(CARGO_PKG_NAME=package["name"], CARGO_PKG_VERSION=package["version"])
    output = scratch / "private"
    flags = tools["compiler_args"](options, stage / "src/lib.rs", output, "link")
    flags[flags.index("semaprax_opt904_scope")] = "semaprax_capture_scope"
    start = flags.index("opt904_scope") - 1
    flags[start:] = ["-C", "codegen-units=256", "-A", "warnings", "--emit=link", "-o", str(output),
                     "--cfg", "plan_scope", "--check-cfg", "cfg(plan_scope)", "--cfg", 'feature="unstable-workflow-profiling"', "-Awarnings"]
    # A verbose Cargo invocation may omit environment assignments. The generated
    # diagnostics live in the semaprax build-script output matching this build.
    if "OUT_DIR" not in env:
        raise ValueError("set OUT_DIR to the semaprax build-script output of the captured Cargo build")
    subprocess.run([compiler, *flags], cwd=repo, env=env, check=True)
    subprocess.run([output], cwd=repo, env=env, check=True)

if __name__ == "__main__":
    main()
