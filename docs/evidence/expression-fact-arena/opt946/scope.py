"""Run #946 invocation and producer controls in fresh private historical builds."""
import argparse
from itertools import pairwise
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from measure import HERE, REPO, apply_candidate, verify_sources


def attach(root, comparison, variant):
    """Expose the child probe without changing any producer or its visibility."""
    if variant == "candidate":
        apply_candidate(comparison, root)
    else:
        verify_sources(comparison, root, "baseline")
    src = root / "src"
    parent = src
    chain = ("cleanup_plan", "replay", "expression_facts", "arena", "invocation", "scope")
    for name, child in pairwise(chain):
        parent = parent / name
        with parent.with_suffix(".rs").open("a") as out:
            if child == "scope":
                out.write('\n#[path = "scope.rs"] mod scope;\n')
            out.write(f"\npub(crate) use {child}::scope_probe;\n")
    shutil.copyfile(HERE / "scope.rs", parent.parent / "scope.rs")
    with (src / "lib.rs").open("a") as out:
        out.write("""
fn main(){cleanup_plan::scope_probe()}
#[allow(unsafe_code, unused_imports, dead_code)]
#[path = "test_allocation_observer/backing.rs"]
mod scope_meter;
""")


def run(directory, comparison, variant):
    root = directory / variant
    root.mkdir()
    with subprocess.Popen(["git", "archive", comparison["baseline_revision"]],
                          cwd=REPO, stdout=subprocess.PIPE) as archive:
        subprocess.run(["tar", "-xf", "-", "-C", root], stdin=archive.stdout, check=True)
        if archive.wait():
            raise RuntimeError("could not extract pinned source")
    attach(root, comparison, variant)
    env = dict(os.environ, TMPDIR=str(directory), CARGO_TARGET_DIR=str(root / "target"),
               CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0", CARGO_BUILD_JOBS="1")
    command = ["cargo", "rustc", "--locked", "--offline", "-p", "semaprax",
               "--lib", "--crate-type", "bin", "--features", "unstable-workflow-profiling",
               "--", "--check-cfg", "cfg(sparse_candidate)"]
    if variant == "candidate":
        command.extend(["--cfg", "sparse_candidate"])
    subprocess.run(command, cwd=root, env=env, check=True)
    output = subprocess.check_output([root / "target/debug/semaprax"], cwd=root, env=env)
    (directory / f"{variant}.txt").write_bytes(output)
    print(variant, output.decode(), sep="\n", flush=True)
    return work_by_producer(output.decode()), work_by_boundary(output.decode())


ROUTES = ("ordinary", "legacy", "selected")


def work_by_boundary(output):
    """Match work and refusal precedence, allowing layout-specific byte charges."""
    expected = {(depth, duplicate, route) for depth in (513, 514, 515)
                for duplicate in ("false", "true") for route in ROUTES}
    work = {}
    for line in output.splitlines():
        if not line.startswith("boundary "):
            continue
        match = re.fullmatch(
            r"boundary (\d+) (true|false) (\w+) (\w+) work=([1-9]\d*) exact=[1-9]\d* Metrics .+",
            line,
        )
        if not match:
            raise ValueError(f"malformed depth control: {line}")
        depth, duplicate, route, result, units = match.groups()
        key = (int(depth), duplicate, route)
        if key not in expected or key in work:
            raise ValueError(f"unexpected or duplicate depth control: {key}")
        outcome = "depth" if int(depth) > 514 else "duplicate" if duplicate == "true" else "ok"
        if result != outcome:
            raise ValueError(f"{key}: expected {outcome}, observed {result}")
        work[key] = int(units)
    if expected != work.keys():
        raise ValueError(f"missing depth controls: {expected - work.keys()}")
    return work


def work_by_producer(output):
    rows = re.findall(r"^producer (\S+) (\S+) exact=\d+ work=(\d+)$", output, re.MULTILINE)
    work = {(function, route): int(units) for function, route, units in rows}
    expected = {(function, route) for function in ("leaf", "nested", "tiny", "main")
                for route in ROUTES}
    if set(work) != expected or len(rows) != len(expected):
        raise ValueError("missing, duplicate or unexpected producer result")
    return work


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scratch", type=Path, help="existing parent for two private builds")
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="opt946.", dir=args.scratch.resolve()))
    print(work, flush=True)
    receipt = json.loads((HERE / "receipt.json").read_text())
    comparison = receipt["sparse_comparison"]
    baseline = run(work, comparison, "baseline")
    candidate = run(work, comparison, "candidate")
    if baseline != candidate:
        raise ValueError(f"work changed: {baseline} -> {candidate}")
    producers, boundaries = baseline
    print(f"Matched {len(producers)} producer results, {sum(producers.values())} short work limits "
          f"and {len(boundaries)} depth controls")
