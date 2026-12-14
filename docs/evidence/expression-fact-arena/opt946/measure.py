"""Recheck the Darwin arm64 #946 growth and refusal receipt against a built dev rlib."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
REPLAY = "semaprax::cleanup_plan::replay::"
SYMBOLS = (
    "_arena_probe_anchor",
    f"<{REPLAY}expression_facts::arena::Arena>::reserve_next",
    f"{REPLAY}expression_facts::arena::invocation::with_backing",
    f"{REPLAY}lexical_replay::validate_with_index",
)


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def symbol_ranges(binary, symbols=SYMBOLS):
    # The next distinct text address bounds each function. Match its complete
    # demangled name, excluding closures, thunks and generic callers.
    found = {}
    pending = {}
    with subprocess.Popen(
        ["xcrun", "llvm-nm", "--demangle", "--defined-only", "--numeric-sort", binary],
        stdout=subprocess.PIPE, text=True,
    ) as process:
        for line in process.stdout:
            fields = line.strip().split(maxsplit=2)
            if len(fields) != 3 or fields[1] not in ("T", "t"):
                continue
            address, name = int(fields[0], 16), fields[2]
            for previous, start in list(pending.items()):
                if address > start:
                    found[previous] = (start, address)
                    del pending[previous]
            if name in symbols:
                if name in found or name in pending:
                    raise ValueError(f"ambiguous linked function {name}")
                pending[name] = address
        if process.wait():
            raise RuntimeError("llvm-nm failed")
    if set(found) != set(symbols):
        raise ValueError(f"missing linked functions {set(symbols) - set(found)}")
    values = [found[symbols[0]][0]]
    for name in symbols[1:]:
        values.extend(found[name])
    return ",".join(f"{address:x}" for address in values)


def observe(binary, ranges, project, ordinal, sizes):
    manifest = REPO / "examples" / project / "semaprax.toml"
    output = subprocess.check_output(
        [binary, ranges, manifest, str(ordinal), sizes], text=True, cwd=REPO
    )
    growth, summary = output.split("peak ", 1)
    peak, _, error = summary.rstrip().partition("\nerror ")
    return growth.splitlines(keepends=True), int(peak), error


def check_project(binary, ranges, project, expected):
    trace, peak, error = observe(binary, ranges, project, 0, "")
    if error:
        raise ValueError(error)
    events = [row.split() for row in trace]
    sizes = [int(size) for _, size in events]
    lexical = [int(size) for route, size in events if route == "lexical"]
    actual = {
        "growths": len(events),
        "requested_bytes": sum(sizes),
        "lexical_growths": len(lexical),
        "lexical_requested_bytes": sum(lexical),
        "peak_live_bytes": peak,
        "growth_trace_sha256": hashlib.sha256("".join(trace).encode()).hexdigest(),
    }
    for key, value in actual.items():
        if value != expected[key]:
            raise ValueError(f"{project} {key}: measured {value}, recorded {expected[key]}")
    sizes_arg = ",".join(map(str, sorted(set(sizes))))
    for index, function in expected["refused_growths"].items():
        ordinal = int(index)
        reached, _, error = observe(binary, ranges, project, ordinal, sizes_arg)
        message = (f"cleanup plan for function `{function}` failed independent replay: "
                   "physical expression-fact arena allocation refused")
        if reached != trace[:ordinal] or error != message:
            raise ValueError(f"{project} growth {index}: unexpected prefix or refusal {error!r}")
    print(f"{project}: matched {len(trace)} growths, {len(expected['refused_growths'])} refusals")


def verify_fixtures(receipt):
    for name, digest in receipt["fixtures_sha256"].items():
        if sha256(REPO / name) != digest:
            raise ValueError(f"checkout fixture differs: {name}")


def link_probe(library, temporary, build_root=None, comparison=False):
    build_root = build_root or library.parent
    binary = temporary / "probe"
    native = [flag for path in sorted((build_root / "build").glob("*/out"))
              for flag in ("-L", f"native={path}")]
    mode = ["--cfg", "opt946_compare"] if comparison else []
    subprocess.run(["rustc", "--edition=2021", "-C", "force-frame-pointers=yes", *mode,
                    "--extern", f"semaprax={library}", "-L", f"dependency={build_root}/deps",
                    *native, HERE / "probe.rs", "-o", binary],
                   check=True, env={**os.environ, "TMPDIR": str(temporary)})
    return binary


def verify_sources(comparison, root, version):
    for owner in comparison["prototype_sources"]:
        path = root / owner["path"]
        if sha256(path) != owner[f"{version}_sha256"]:
            raise ValueError(f"{version} source SHA-256 differs: {owner['path']}")


def apply_candidate(comparison, root):
    patch = HERE / "sparse-alt.patch"
    if sha256(patch) != comparison["patch_sha256"]:
        raise ValueError("sparse patch SHA-256 differs")
    verify_sources(comparison, root, "baseline")
    subprocess.run(["git", "apply", "--check", patch], cwd=root, check=True)
    subprocess.run(["git", "apply", patch], cwd=root, check=True)
    verify_sources(comparison, root, "candidate")


def verify_sparse_patch(comparison, directory):
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        temporary = Path(tmp)
        for owner in comparison["prototype_sources"]:
            source = owner["path"]
            path = temporary / source
            data = subprocess.check_output(
                ["git", "show", f"{comparison['baseline_revision']}:{source}"], cwd=REPO,
            )
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)

        apply_candidate(comparison, temporary)
        arena = (temporary / "src/cleanup_plan/replay/expression_facts/arena.rs").read_text()
        lookup = arena[arena.index("    fn fact_at("):arena.index("    fn store_fact(")]
        clear = arena[arena.index("    fn clear_ordered("):arena.index("    pub(super) fn len(")]
        methods = temporary / "order_methods.rs"
        methods.write_text("impl Arena {\n" + lookup.replace("CallFact<'hir>", "Logged")
                           + clear + "}\n")
        order_probe = temporary / "drop-order"
        subprocess.run(["rustc", "--edition=2021", "--test", "-D", "warnings",
                        HERE / "drop_order.rs", "-o", order_probe], check=True,
                       env={**os.environ, "OPT946_ORDER_METHODS": str(methods), "TMPDIR": tmp})
        subprocess.run([order_probe], check=True)
        subprocess.run(["git", "apply", "--reverse", HERE / "sparse-alt.patch"],
                       cwd=temporary, check=True)
        verify_sources(comparison, temporary, "baseline")
    print("Measured sparse patch and inverse verified against all six source hashes")


def compare_projects(receipt, comparison, libraries, build_root):
    with tempfile.TemporaryDirectory(dir=libraries[0].parent) as tmp:
        temporary = Path(tmp)
        for name, source in comparison["synthetic_files"].items():
            path = temporary / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(source.encode())
        for variant, library in zip(("baseline", "candidate"), libraries):
            print(f"{variant} rlib SHA-256 {sha256(library)} "
                  f"(measured {comparison['library_sha256'][variant]})", flush=True)
            binary = link_probe(library, temporary, build_root, comparison=True)
            symbols = SYMBOLS
            if variant == "candidate":
                symbols += (f"<{REPLAY}expression_facts::arena::Arena>::store_fact",)
            ranges = symbol_ranges(binary, symbols)
            for project, expected in comparison["projects"].items():
                root = REPO / "examples" if project in receipt["projects"] else temporary
                manifest = (root / project / "semaprax.toml").resolve()
                check_comparison(binary, ranges, manifest, expected, variant, comparison)


def check_comparison(binary, ranges, manifest, expected, variant, comparison):
    def observe(ordinal):
        data = subprocess.check_output([binary, ranges, manifest, str(ordinal), ""], text=True)
        return data.splitlines(keepends=True)

    def field(name):
        prefix = name + " "
        value, = (row.removeprefix(prefix).strip() for row in rows if row.startswith(prefix))
        return value

    rows = observe(0)
    trace = [row for row in rows if row.startswith("allocation ")]
    ordinal, capacity, outer, nested = map(int, field("invoice").split())
    if (ordinal, capacity) != (0, comparison["builder_capacity_bytes"]):
        raise ValueError(f"builder scope differs: {manifest}")
    for field_name in ("revision", "semantic-graph-sha256"):
        key = "project_revision" if field_name == "revision" else "semantic_graph_sha256"
        if field(field_name) != expected[key]:
            raise ValueError(f"{manifest} {field_name} differs")
    actual = {
        "requests": len(trace),
        "requested_bytes": sum(int(row.split()[-1]) for row in trace),
        "peak_live_bytes": int(field("peak")),
        "outer_builder_debits": outer,
        "child_ledger_debits": nested,
        "cleanup_validation_inclusive_debits": int(field("cleanup")),
        "growth_trace_sha256": hashlib.sha256("".join(trace).encode()).hexdigest(),
    }
    receipt = expected[variant]
    for key, value in actual.items():
        if value != receipt[key]:
            raise ValueError(f"{variant} {manifest} {key}: measured {value}, recorded {receipt[key]}")
    for index, error in receipt["physical_refusals"].items():
        ordinal = int(index)
        prefix = observe(ordinal)
        reached = [row for row in prefix if row.startswith("allocation ")]
        if reached != trace[:ordinal] or f"error {error}\n" not in prefix:
            raise ValueError(f"{variant} {manifest} growth {ordinal}: allocation refusal differs")
    print(f"{variant} {manifest.parent.name}: matched {len(trace)} growths, invoices, graph, "
          f"and {len(receipt['physical_refusals'])} refusals", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("library", nargs="?", type=Path, help="Cargo dev profile's libsemaprax.rlib")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--verify-sparse-patch", type=Path, metavar="SCRATCH")
    modes.add_argument("--compare-sparse", nargs=2, type=Path, metavar=("BASELINE", "CANDIDATE"))
    parser.add_argument("--build-root", type=Path, help="reused debug/ directory for dependencies")
    options = parser.parse_args()
    if sum(value is not None for value in (
            options.library, options.verify_sparse_patch, options.compare_sparse)) != 1:
        parser.error("choose a library, --verify-sparse-patch, or --compare-sparse")
    receipt = json.loads((HERE / "receipt.json").read_text())
    comparison = receipt["sparse_comparison"]
    if options.verify_sparse_patch:
        verify_sparse_patch(comparison, options.verify_sparse_patch.resolve())
        return
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        parser.error("this native stack sampler requires Darwin arm64")
    verify_fixtures(receipt)
    if options.compare_sparse:
        compare_projects(receipt, comparison, [path.resolve() for path in options.compare_sparse],
                         options.build_root)
        return
    library = options.library.resolve()
    measured = sha256(library)
    print(f"linked rlib SHA-256 {measured} (baseline {receipt['library_sha256']})", flush=True)
    with tempfile.TemporaryDirectory(dir=library.parent) as tmp:
        binary = link_probe(library, Path(tmp), options.build_root)
        ranges = symbol_ranges(binary)
        for project, expected in receipt["projects"].items():
            check_project(binary, ranges, project, expected)


if __name__ == "__main__":
    main()
