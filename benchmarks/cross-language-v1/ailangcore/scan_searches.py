"""Count native map searches inside checked key scans and time separate builds.

Pass two trusted scan_capture binaries as --before and --after and an existing
--scratch directory. Setup and the between-phase update are outside each scan.
"""

import argparse
import json
from pathlib import Path
import platform
import re
import shutil
import statistics
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import scan_cost as scan  # noqa: E402
import scan_source as fixture  # noqa: E402

COLD = 16
ORDER = ("before", "after")
SEARCH = re.compile(rb"\bbool spx_collection_search_v2\([^;{}]*\)\s*\{")


def surround(match):
    return (b"        begin_scan();\n" + match[0] +
            b"\n        if (spx_status != SPX_STATUS_SUCCESS) abort();\n"
            b"        end_scan(" + match[1] + b");")


def prepare(work, emitter, cc, source):
    work.mkdir()
    raw = scan.run(work, emitter, data=source)
    timed, sites = scan.CALL.subn(surround, raw)
    scan.require(sites == 2, "expected one scan site in each phase")
    counted, definitions = SEARCH.subn(
        lambda m: m[0] + b"\n    if (active) ++scan_searches;", timed
    )
    scan.require(definitions == 1, "expected one map search helper definition")

    # COUNTS already sets active around exactly the pass calls. Keep its
    # allocation checks and report searches after the existing four counters.
    driver = scan.DRIVER.read_bytes()
    marker = b"static int active;"
    report = b"fixture_allocations, fixture_frees, requested, peak);"
    scan.require(driver.count(marker) == driver.count(report) == 1, "driver changed")
    driver = driver.replace(marker, marker + b"\nstatic volatile size_t scan_searches;")
    driver = driver.replace(report, report + b'\n    printf("%zu\\n", scan_searches);')
    instrumented = work / "count.c"
    instrumented.write_bytes(driver)
    native = work / "native.c"
    native.write_bytes(counted)
    scan.run(work, cc, *scan.FLAGS, "-DCOUNTS", "-I", scan.ALLOC.parent,
             instrumented, "-o", "counts")
    result, first, second, calls, allocs, frees, requested, peak, searches = scan.read(work, "counts")
    scan.require((allocs, frees, requested, peak) == (0, 0, 0, 0), "unexpected scan allocation")
    visits = calls * scan.ROWS
    scan.require(searches == visits * (2 if work.name == "before" else 1), (work.name, searches))

    # Restore the time-only code before compiling the unchanged timing driver.
    native.write_bytes(timed)
    scan.run(work, cc, *scan.FLAGS, "-I", work, scan.DRIVER, "-o", "timed")
    return dict(result=result, pass_results=[first, second], calls=calls, visits=visits,
                searches=searches, scan_ns=[], emitted_sha256=scan.digest(raw),
                timed_sha256=scan.digest(timed), counted_sha256=scan.digest(counted),
                counter_driver_sha256=scan.digest(driver))


def elapsed(work):
    _, _, _, _, ns = scan.read(work, "timed")
    scan.require(ns > 0, "missing monotonic time")
    return ns


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in (*ORDER, "scratch"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--cc", default="clang")
    args = parser.parse_args()
    emitters = {name: getattr(args, name) for name in ORDER}
    scan.require(all(p.is_absolute() for p in (*emitters.values(), args.scratch)), "absolute paths")
    cc = shutil.which(args.cc)
    scan.require(cc, "missing C compiler")
    scan.require((scan.ROWS, scan.REPEATS, scan.SAMPLES) == (64, 64, 7), "study dimensions")
    source = fixture.source("keys", scan.ROWS, COLD, scan.REPEATS).encode()
    files = [Path(__file__), Path(scan.__file__), Path(fixture.__file__),
             scan.DRIVER, scan.ALLOC, HERE / "scan_capture.rs"]

    def snapshot():
        paths = {p.name: p for p in files} | emitters
        return {key: scan.digest(p.read_bytes()) for key, p in paths.items()}

    hashes = snapshot()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        version = scan.run(work, cc, "--version").decode().splitlines()[0]
        cases = {name: prepare(work / name, emitters[name], cc, source) for name in ORDER}
        for name in ORDER:
            elapsed(work / name)
        for i in range(scan.SAMPLES):
            for name in ORDER[::-1] if i % 2 else ORDER:
                cases[name]["scan_ns"].append(elapsed(work / name))
        for case in cases.values():
            case["median_ns"] = statistics.median(case["scan_ns"])
    scan.require(hashes == snapshot(), "inputs changed")
    print(json.dumps(dict(schema="semaprax.scan-searches.v1", platform=platform.platform(),
                          python=platform.python_version(), compiler=version, flags=scan.FLAGS,
                          files_sha256=hashes, source_sha256=scan.digest(source), mode="keys",
                          rows=scan.ROWS, repeats_per_phase=scan.REPEATS, cold_bytes=COLD,
                          warmups_each=1, alternating=True, first=ORDER[0], cases=cases),
                     sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
