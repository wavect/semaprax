"""Audit paired seven-edit timings and estimate session amortization offline."""

import argparse
import copy
import hashlib
import json
from pathlib import Path
import re
from statistics import median
import sys


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
GRAPH = ROOT / "scripts/graph_review"
SESSION = "sha256:080a4663e8418be2d3a24547a788c502457eddf1810fe58ed5684b50aca1b465"
COMPARISON = "sha256:95ca8aca3b62bd9483af6c60d8b480fc5d37c9b6f036ee374cb9643748691362"
PHASES = ("initialization_ns", "elapsed_ns", "teardown_ns", "total_ns")
MODES = ("baseline", "fast", "vera")
MAX_BATCHES = 128 // 7


def require(condition, message):
    if not condition:
        raise ValueError(message)


def encode(value):
    return (
        json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n"
    ).encode()


def digest(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def identity(value):
    require(
        type(value) is str and re.fullmatch("sha256:[0-9a-f]{64}", value),
        "invalid identity",
    )
    return value


def read(path, expected=None):
    limit = 1 << 20
    require(path.is_file(), "missing capture")
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    require(len(raw) <= limit, "oversized capture")
    if expected:
        require(digest(raw) == expected, "reference drift")
    result = json.loads(raw.decode("utf8"))
    require(type(result) is dict and encode(result) == raw, "noncanonical capture")
    return result


def same(left, right, message):
    # JSON booleans and floating-point values must fail integer comparisons.
    require(encode(left) == encode(right), message)


def checkout_tools(reference):
    # Resolve only the source manifest from the pinned fixture. Capture keys
    # never choose files to open or executables to run.
    tools = copy.deepcopy(reference["tools"])
    engine = tools["engine"]
    for folder, pins in (
        (ROOT, tools["drivers"]),
        (GRAPH, tools["batch"]),
        (GRAPH, engine["engine"]["review"]),
    ):
        for name in pins:
            pins[name] = digest((folder / name).read_bytes())
    engine["driver"] = digest((GRAPH / "preview_edit.py").read_bytes())
    engine["delta"] = digest((GRAPH / "proof_delta.py").read_bytes())
    return tools


def check_tools(reference, tools, comparison, *, archive_xiv=False):
    expected = checkout_tools(reference)
    if archive_xiv:
        expected["drivers"]["scripts/graph_review/preview_worker.rs"] = XIV_WORKER
    for name in ("compiler", "library"):
        expected[name] = identity(tools[name])
    require(comparison["compiler"] == tools["compiler"], "compiler mismatch")
    cli = identity(comparison["cli"])
    require(
        len({cli, tools["compiler"], tools["library"]}) == 3,
        "independent CLI, worker and library required",
    )
    same(tools, expected, "stale source pins or runtime drift")
    same(
        comparison,
        dict(
            expected,
            cli=cli,
            comparison=digest((HERE / "compare_worker.py").read_bytes()),
        ),
        "comparison tool drift",
    )


def check_work(actual, recorded):
    expected = copy.deepcopy(recorded)
    cache = actual["fast"]["setup_cache"]
    size, checked = cache["bytes"], cache["compared_bytes"]
    require(
        type(size) is int and type(checked) is int and size <= 256 << 20,
        "invalid cache",
    )
    # Two pinned files. Setup reads the worker four times and solver once.
    # Preview reads the solver twice, all other hits are worker comparisons.
    worker, remainder = divmod(checked - size, 3)
    solver = size - worker
    require(not remainder and min(worker, solver) >= 1 << 20, "invalid setup reads")
    for phase, reads in (("setup_cache", 1), ("acceleration", 2)):
        row = expected["fast"][phase]
        row.update(
            bytes=size, compared_bytes=(row["hits"] - reads) * worker + reads * solver
        )
    same(actual, expected, "work count drift")
    return worker, solver


def difference(left, right):
    return {key: left[key] - right[key] for key in PHASES}


def estimate(delta):
    total, preview = delta["total_ns"], delta["elapsed_ns"]
    first = None
    if total <= 0:
        first = 1
    elif preview < 0:
        first = 1 + (total + (-preview) - 1) // (-preview)
    last = 1 + (-total) // preview if total <= 0 and preview > 0 else None
    return dict(
        first_nonpositive_batch=first,
        last_nonpositive_batch=last,
        session_batch_limit=MAX_BATCHES,
        attainable_within_limit=first is not None and first <= MAX_BATCHES,
    )


def medians(rows):
    return {key: median(r[key] for r in rows) for key in PHASES}


def summarize(case, rotation):
    timings = case["timings"]
    require(type(timings) is dict and set(timings) == set(MODES), "missing mode")
    for rows in timings.values():
        require(
            type(rows) is list and len(rows) == len(rotation), "incomplete rotations"
        )
        for row in rows:
            require(
                type(row) is dict
                and set(row) == set(PHASES)
                and all(type(v) is int and 0 <= v < 1 << 63 for v in row.values())
                and row["initialization_ns"]
                and row["elapsed_ns"]
                and row["total_ns"] == sum(row[k] for k in PHASES[:-1]),
                "invalid timing or total",
            )
    summary = {k: medians(rows) for k, rows in timings.items()}
    same(summary, case["medians"], "median drift")
    pairs = []
    for index, order in enumerate(rotation):
        samples = {mode: timings[mode][index] for mode in order}
        pairs.append(
            dict(
                order=order,
                samples=samples,
                fast_minus_vera_ns=difference(samples["fast"], samples["vera"]),
            )
        )
    delta = difference(summary["fast"], summary["vera"])
    return dict(
        pairs=pairs,
        medians=summary,
        fast_minus_vera_ns=delta,
        median_paired_delta_ns=medians([p["fast_minus_vera_ns"] for p in pairs]),
        estimated_break_even=estimate(delta),
    )


# Only the exact previously committed pair may use the historical worker.
# The CLI always requires current producer identities.
XIV_WORKER = "sha256:e4a3fa456575d5aa896f463c047883d3c8d0c8d301a6e35393e7ce625110cbd9"


def audit(session, comparison, historical=None, *, archive_xiv=False):
    if archive_xiv:
        require(
            digest(encode(session))
            == "sha256:e75649991f3b359940ce4c1513d6b4a4c70073cd2b244f61218d1ca32c092f7f"
            and digest(encode(comparison))
            == "sha256:6104536a43701c45f2a1634cbda5621ed6e9e77c6958dafa577ef17d5c33cc95",
            "wrong historical session or comparison",
        )
    reference = read(HERE / "resident-session.json", SESSION)
    oracle = read(HERE / "resident-cli.json", COMPARISON)
    if historical is not None:
        same(historical, reference, "historical capture drift")
    check_tools(
        reference, session["tools"], comparison["tools"], archive_xiv=archive_xiv
    )
    same(comparison, dict(oracle, tools=comparison["tools"]), "CLI work or reply drift")
    same(
        session,
        dict(reference, tools=session["tools"], cases=session["cases"]),
        "session mode or rotation drift",
    )
    require(set(session["cases"]) == set(reference["cases"]), "missing workload")
    # The cold preview embeds the compiler digest and preview_edit.tools().
    # A different timing harness or comparison CLI cannot change those bytes.
    same_producer = all(
        session["tools"][key] == reference["tools"][key]
        for key in ("compiler", "engine")
    )
    summaries, replies, sizes = {}, {}, set()
    for name, saved in reference["cases"].items():
        case = session["cases"][name]
        same(
            case,
            dict(
                saved,
                **{k: case[k] for k in ("timings", "medians", "counts", "reports")},
            ),
            "workload, decision or Vera reply drift",
        )
        sizes.add(check_work(case["counts"], saved["counts"]))
        require(
            type(case["reports"]) is list and len(case["reports"]) == 7,
            "missing reports",
        )
        if same_producer:
            same(case["reports"], saved["reports"], "archived report digest drift")
        for source, reply in zip(
            saved["sources"]["semaprax"], case["reports"], strict=True
        ):
            require(
                replies.setdefault(source, identity(reply)) == reply,
                "inconsistent report for repeated source",
            )
        result = summaries[name] = summarize(case, session["rotation"])
        if historical is not None:
            result["fast_minus_historical_fast_ns"] = difference(
                result["medians"]["fast"], saved["medians"]["fast"]
            )
    require(len(set(replies.values())) == len(replies), "collapsed reports")
    require(len(sizes) == 1, "cache inventory mismatch")
    return dict(
        schema="semaprax.preview-startup-cost.v1",
        authority="none",
        inputs=dict(
            session=digest(encode(session)),
            comparison=digest(encode(comparison)),
            historical=SESSION if historical is not None else None,
            analyzer=digest(Path(__file__).read_bytes()),
        ),
        tools=comparison["tools"],
        cases=summaries,
        estimate_model="total_delta_ns + (batches - 1) * elapsed_delta_ns using differences of medians",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--session", required=True, type=Path)
    parser.add_argument("--comparison", required=True, type=Path)
    parser.add_argument("--historical", type=Path)
    args = parser.parse_args()
    try:
        prior = read(args.historical, SESSION) if args.historical else None
        report = audit(read(args.session), read(args.comparison), prior)
    except (OSError, KeyError, TypeError, RecursionError, ValueError) as error:
        parser.error(f"startup comparison refused. {error}")
    sys.stdout.buffer.write(encode(report))


if __name__ == "__main__":
    main()
