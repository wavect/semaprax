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


def symbol_ranges(binary):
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
            if name in SYMBOLS:
                if name in found or name in pending:
                    raise ValueError(f"ambiguous linked function {name}")
                pending[name] = address
        if process.wait():
            raise RuntimeError("llvm-nm failed")
    if set(found) != set(SYMBOLS):
        raise ValueError(f"missing linked functions {set(SYMBOLS) - set(found)}")
    values = [found[SYMBOLS[0]][0]]
    for name in SYMBOLS[1:]:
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("library", type=Path, help="Cargo dev profile's libsemaprax.rlib")
    library = parser.parse_args().library.resolve()
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        parser.error("this native stack sampler requires Darwin arm64")
    receipt = json.loads((HERE / "receipt.json").read_text())
    for name, digest in receipt["fixtures_sha256"].items():
        if sha256(REPO / name) != digest:
            raise ValueError(f"checkout fixture differs: {name}")
    measured = sha256(library)
    print(f"linked rlib SHA-256 {measured} (baseline {receipt['library_sha256']})", flush=True)
    with tempfile.TemporaryDirectory(dir=library.parent) as tmp:
        binary = Path(tmp) / "probe"
        native = [flag for path in sorted((library.parent / "build").glob("*/out"))
                  for flag in ("-L", f"native={path}")]
        subprocess.run(["rustc", "--edition=2021", "-C", "force-frame-pointers=yes",
                        "--extern", f"semaprax={library}", "-L", f"dependency={library.parent}/deps",
                        *native, HERE / "probe.rs", "-o", binary],
                       check=True, env={**os.environ, "TMPDIR": tmp})
        ranges = symbol_ranges(binary)
        for project, expected in receipt["projects"].items():
            check_project(binary, ranges, project, expected)


if __name__ == "__main__":
    main()
