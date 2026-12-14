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
    for name in ("scope.rs", "alternating.rs", "lookup.rs", "status.rs"):
        shutil.copyfile(HERE / name, parent.parent / name)
    replay = src / "cleanup_plan" / "replay"
    receiving = replay / "expression_facts" / "receiving"
    with (receiving / "retained.rs").open("a") as out:
        out.write("\npub(super) const SCOPE_MIN_ROWS: usize = case_certified::retained_lookup::MIN_ROWS;\n")
    with receiving.with_suffix(".rs").open("a") as out:
        out.write("\npub(super) const SCOPE_MIN_ROWS: usize = retained::SCOPE_MIN_ROWS;\n")
    with replay.with_suffix(".rs").open("a") as out:
        out.write("\n#[cfg(not(test))] mod primitive_fixture;\n")
    with (replay / "selected_entry.rs").open("a") as out:
        out.write('\n#[path = "selected_scope.rs"] pub(super) mod selected_scope;\n')
    shutil.copyfile(HERE / "selected_scope.rs", replay / "selected_scope.rs")
    with (src / "lib.rs").open("a") as out:
        out.write("""
fn main(){cleanup_plan::scope_probe()}
#[allow(unsafe_code, unused_imports, dead_code)]
#[path = "test_allocation_observer/backing.rs"]
mod scope_meter;
""")


def build(directory, comparison, variant, *, instrument=None):
    root = directory / variant
    root.mkdir()
    with subprocess.Popen(["git", "archive", comparison["baseline_revision"]],
                          cwd=REPO, stdout=subprocess.PIPE) as archive:
        subprocess.run(["tar", "-xf", "-", "-C", root], stdin=archive.stdout, check=True)
        if archive.wait():
            raise RuntimeError("could not extract pinned source")
    attach(root, comparison, variant)
    if instrument is not None:
        instrument(root)
    env = dict(os.environ, TMPDIR=str(directory), CARGO_TARGET_DIR=str(root / "target"),
               CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0", CARGO_BUILD_JOBS="1")
    command = ["cargo", "rustc", "--locked", "--offline", "-p", "semaprax",
               "--lib", "--crate-type", "bin", "--features", "unstable-workflow-profiling",
               "--", "--check-cfg", "cfg(sparse_candidate)"]
    if variant == "candidate":
        command.extend(["--cfg", "sparse_candidate"])
    subprocess.run(command, cwd=root, env=env, check=True)
    return root, env


def run(directory, comparison, variant):
    root, env = build(directory, comparison, variant)

    def capture(suffix, *arguments):
        output = subprocess.check_output([root / "target/debug/semaprax", *arguments],
                                         cwd=root, env=env)
        (directory / f"{variant}{suffix}.txt").write_bytes(output)
        print(variant, output.decode(), sep="\n", flush=True)
        return output.decode()

    return parse_controls(capture)


def recorded(variant):
    def read(suffix, *_):
        return (HERE / f"scope-{variant}{suffix}.txt").read_text(encoding="utf-8")

    return parse_controls(read)


def parse_controls(read):
    text = read("")
    check_invocations(text)
    alternating = read("-alternating", "--alternating")
    lookup = read("-lookup", "--lookup")
    status = read("-status", "--status")
    return (work_by_producer(text), work_by_boundary(text), session_results(text),
            alternating_results(alternating), lookup_results(lookup), status_results(status))


ROUTES = ("ordinary", "legacy", "selected")


def alternating_results(output):
    """Match the reused owner and Selected work, without equating their prices."""
    leases = re.findall(r"^leases work=([1-9]\d*) charged=[1-9]\d* Metrics .+$", output, re.MULTILINE)
    if len(leases) != 1:
        raise ValueError("expected one successful sequence of arena leases")
    check_invocations(output)
    return int(leases[0]), session_results(output, ("alternating",))


def check_invocations(output):
    """Check each run against its own invoice, including first refusal and floor."""
    rows = []
    for line in output.splitlines():
        if not line.startswith("invocation limit"):
            continue
        match = re.fullmatch(
            r"invocation limit=(\d+) floor=(\d+) ok=(true|false) failed=(true|false) "
            r"used=(\d+) first=(?:None|Some\(\((\d+), (\d+), (\d+)\)\))", line,
        )
        if not match:
            raise ValueError(f"malformed invocation: {line}")
        limit, floor, ok, failed, used, requested, remaining, reserved = match.groups()
        limit, floor, used = map(int, (limit, floor, used))
        if ok == failed or (requested is None) != (ok == "true"):
            raise ValueError("inconsistent invocation result")
        if requested is not None:
            if (int(reserved) != floor or int(remaining) != limit - used
                    or int(requested) <= int(remaining) - floor):
                raise ValueError("inconsistent first refusal")
        rows.append((limit, floor, ok == "true", used))
    if len(rows) != 6:
        raise ValueError("expected six ordinary invocation controls")
    ample, _, _, exact = rows[0]
    short_used = rows[3][3]
    if not 0 <= short_used < exact < ample or rows != [
        (ample, 0, True, exact), (exact, 0, True, exact), (exact + 1, 1, True, exact),
        (exact - 1, 0, False, short_used), (exact, 1, False, short_used), (0, 0, False, 0),
    ]:
        raise ValueError("unexpected ordinary invocation boundaries")


def status_results(output):
    """Compare diagnostic identities across layouts separately from their costs."""
    check_invocations(output)
    rows = [line for line in output.splitlines() if line.startswith("status ")]
    header = rows and re.fullmatch(r"status rows=(\d+) calls=64 minimum=([1-9]\d*)", rows[0])
    if not header:
        raise ValueError("missing retained status population")
    count, minimum = map(int, header.groups())
    if count < max(64, minimum):
        raise ValueError("insufficient rows for the retained path")
    results = {}
    for line in rows[1:]:
        match = re.fullmatch(
            r"status position=(\d+) row=(\d+) case=(\w+) charged=[1-9]\d* "
            r"Metrics .+ full=[1-9]\d* Metrics .+ expected=(Diagnostic .+) early=(Diagnostic .+)", line,
        )
        if not match:
            raise ValueError(f"malformed status result: {line}")
        position, row, case, diagnostic, early = match.groups()
        key = int(position), case
        if key in results or int(row) >= count:
            raise ValueError(f"duplicate or out-of-range status result: {key}")
        results[key] = int(row), diagnostic, early
    cases = ("missing", "plain", "wrong", "duplicate")
    positions = (0, 32, 63)
    if set(results) != {(pos, case) for pos in positions for case in cases}:
        raise ValueError("unexpected retained status controls")
    last = -1
    for pos in positions:
        indexes, diagnostics, early = zip(*(results[pos, case] for case in cases))
        if len(set(indexes)) != 1 or indexes[0] <= last or len(set(diagnostics)) != len(cases):
            raise ValueError("status queries lost their order or diagnostic distinctions")
        if any(before == after for before, after in zip(early, diagnostics)):
            raise ValueError("status inventory and lookup errors must remain distinct")
        last = indexes[0]
    return count, results


def session_results(output, subjects=("leaf", "nested", "tiny", "main", "combined")):
    """Check all whole-session outcomes before comparing work across layouts."""
    cases = {
        "ample": ("ok", "false"), "exact": ("ok", "false"), "floor": ("ok", "false"),
        "short": ("paid", "true"), "reserved": ("paid", "true"), "zero": ("unpaid", "true"),
        "local-short": ("paid", "false"), "local-zero": ("unpaid", "false"),
        "work-short": ("paid", "false"), "work-zero": ("paid", "false"),
    }
    expected = {(name, case) for name in subjects
                for case in cases}
    results = {}
    for line in output.splitlines():
        if not line.startswith("session "):
            continue
        match = re.fullmatch(
            r"session (\w+) ([\w-]+) (\w+) work=(\d+) local=(\d+) debit=(\d+) "
            r"failed=(true|false) Metrics .+", line,
        )
        if not match:
            raise ValueError(f"malformed session control: {line}")
        name, case, outcome, work, local, debit, failed = match.groups()
        key = (name, case)
        if key not in expected or key in results or (outcome, failed) != cases[case]:
            raise ValueError(f"unexpected session control: {line}")
        if outcome == "ok" and not all(map(int, (work, local, debit))):
            raise ValueError(f"missing session charges: {line}")
        results[key] = int(work)
    if expected != results.keys():
        raise ValueError(f"missing session controls: {expected - results.keys()}")
    return results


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


def lookup_results(output):
    """Check all accessor populations, including one absent ID per function."""
    populations = {"tails": (3, 2, 4), "alternating": (272, 554, 9)}
    reads = {}
    for line in output.splitlines():
        if not line.startswith("lookup "):
            continue
        row = re.fullmatch(
            r"lookup (\w+) calls=(\d+) plain=(\d+) absent=(\d+) work=([1-9]\d*) "
            r"charged=[1-9]\d* Metrics .+", line,
        )
        if not row:
            raise ValueError(f"malformed lookup control: {line}")
        name, calls, plain, absent, work = row.groups()
        if name in reads or populations.get(name) != tuple(map(int, (calls, plain, absent))):
            raise ValueError(f"unexpected lookup population: {line}")
        reads[name] = int(work)
    if reads.keys() != populations.keys():
        raise ValueError(f"missing lookup controls: {populations.keys() - reads.keys()}")
    return work_by_producer(output, ("leaf", "tiny", "single", "main")), reads


def work_by_producer(output, subjects=("leaf", "nested", "tiny", "main")):
    rows = re.findall(r"^producer (\S+) (\S+) exact=\d+ work=(\d+)$", output, re.MULTILINE)
    work = {(function, route): int(units) for function, route, units in rows}
    expected = {(function, route) for function in subjects
                for route in ROUTES}
    if set(work) != expected or len(rows) != len(expected):
        raise ValueError("missing, duplicate or unexpected producer result")
    return work


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("scratch", type=Path, nargs="?", help="existing parent for two private builds")
    mode.add_argument("--check-recorded", action="store_true",
                      help="compare saved controls without compiling or executing Rust")
    args = parser.parse_args()
    if args.check_recorded:
        print("Checking recorded transcripts only")
        baseline, candidate = recorded("baseline"), recorded("candidate")
    else:
        work = Path(tempfile.mkdtemp(prefix="opt946.", dir=args.scratch.resolve()))
        print(work, flush=True)
        receipt = json.loads((HERE / "receipt.json").read_text())
        comparison = receipt["sparse_comparison"]
        baseline = run(work, comparison, "baseline")
        candidate = run(work, comparison, "candidate")
    if baseline != candidate:
        raise ValueError("work or status diagnostics changed between arena layouts")
    producers, boundaries, sessions, (leases, alternating), (tails, reads), (_, statuses) = baseline
    print(f"Matched {len(producers)} producer results, {sum(producers.values())} short work limits, "
          f"{len(boundaries)} depth controls and {len(sessions) + len(alternating)} session controls, "
          f"including alternating sizes with {leases} lease work units. "
          f"Matched {len(tails)} bare-tail producers, {sum(tails.values())} short work limits "
          f"and {len(reads)} lookup populations. Matched {len(statuses)} retained status errors.")
