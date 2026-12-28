"""Measure checked owned row scans. Run with a trusted local scan_capture binary."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import scan_source as fixture  # noqa: E402

ALLOC = HERE.parents[2] / "tests/native_owned_utf8_settlement_v1/allocations.c"
DRIVER = HERE / "scan_driver.c"
ROWS = REPEATS = 64
MODES = ("values", "keys")
SAMPLES = 7
FLAGS = ["-O2", "-std=c11", "-Wall", "-Wextra", "-Werror", f"-DREPEATS={REPEATS}"]
CALL = re.compile(
    rb"^ +spx_status = spx_decl_7363616e2e70617373\(spx_ctx, [^;\n]+, &(spx_internal_\d+)\);$",
    re.MULTILINE,
)


def require(ok, detail):
    if not ok:
        raise ValueError(detail)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def run(work, *argv, data=b""):
    proc = subprocess.run(argv, cwd=work, input=data, capture_output=True, timeout=60)
    require(not proc.returncode and not proc.stderr, (argv, proc.returncode, proc.stderr[:1000]))
    return proc.stdout


def compile_case(work, emit, cc, mode, cold):
    work.mkdir()
    source = fixture.source(mode, ROWS, cold, REPEATS).encode()
    native = run(work, emit, data=source)

    def surround(m):
        return (b"        begin_scan();\n" + m[0] +
                b"\n        if (spx_status != SPX_STATUS_SUCCESS) abort();\n"
                b"        end_scan(" + m[1] + b");")

    measured, count = CALL.subn(surround, native)
    require(count == 2, "expected one scan call site in each phase")
    (work / "native.c").write_bytes(measured)
    for name, extra in (("counts", ["-DCOUNTS"]), ("timed", [])):
        run(work, cc, *FLAGS, *extra, "-I", work, "-I", ALLOC.parent, DRIVER, "-o", name)
    return dict(source=digest(source), emitted_c=digest(native), measured_c=digest(measured))


def read(work, name):
    out = list(map(int, run(work, work / name).split()))
    first, second = fixture.phases(ROWS)
    expected = [fixture.expected(ROWS, REPEATS), first, second, 2 * REPEATS]
    require(out[:4] == expected, (work.name, out, expected))
    return out


def measure(root, emit, cc, cold):
    dirs = {m: root / f"{m}-{cold}" for m in MODES}
    cases = {}
    for mode, work in dirs.items():
        labels = compile_case(work, emit, cc, mode, cold)
        result, first, second, calls, allocs, frees, requested, peak = read(work, "counts")
        visits = ROWS * calls
        require(allocs == frees == (visits if mode == "values" else 0), (mode, allocs, frees))
        require(requested == allocs * peak and bool(peak) == bool(allocs),
                "expected one live allocation at a time")
        if allocs:
            require(peak >= cold + 1, "cold payload was not materialized")
        cases[mode] = dict(sha256=labels, result=result, pass_results=[first, second],
                           calls=calls, visits=visits, allocations=allocs, frees=frees,
                           requested_bytes=requested, peak_live_bytes=peak, scan_ns=[])
        read(work, "timed")  # warmup
    for i in range(SAMPLES):
        for mode in MODES[::-1] if i % 2 else MODES:
            *_, ns = read(dirs[mode], "timed")
            require(ns > 0, "missing monotonic time")
            cases[mode]["scan_ns"].append(ns)
    for case in cases.values():
        median = statistics.median(case["scan_ns"])
        case.update(median_ns=median, rows_per_second=round(1e9 * case["visits"] / median))
    return dict(cold_bytes=cold, cases=cases)


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--emit", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--cc", default="clang")
    args = parser.parse_args()
    require(args.emit.is_absolute() and args.scratch.is_absolute(), "use absolute paths")
    cc = shutil.which(args.cc)
    require(cc, "missing C compiler")
    paths = [Path(__file__), Path(fixture.__file__), DRIVER, ALLOC, HERE / "scan_capture.rs"]

    def snapshot():
        return {p.name: digest(p.read_bytes()) for p in paths}

    files = snapshot()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        compiler = run(root, cc, "--version").decode().splitlines()[0]
        rows = [measure(Path(root), args.emit, cc, n) for n in (16, 16384)]
    require(snapshot() == files, "measurement files changed")
    print(json.dumps(dict(schema="semaprax.row-scan.v1", platform=platform.platform(),
                          compiler=compiler, flags=FLAGS, files=files, rows=rows,
                          warmups_each=1, alternating=True, first=MODES[0]),
                     indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
