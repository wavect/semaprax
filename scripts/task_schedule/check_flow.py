"""Exercise the session proof profile on real checked source and altered receipts."""

import argparse
from copy import deepcopy
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import flow
from recording import digest, encode, require
from schedule import execute


def refuse(reason, fn, *args):
    try:
        fn(*args)
    except ValueError as exc:
        if reason in str(exc):
            return
        raise
    raise AssertionError(f"accepted invalid case: {reason}")


def check_model(trace):
    model = trace["model"]
    report = trace["report"]
    require(report["blocked"] and report["witness"], "incomplete deadlock witness")
    for item in report["witness"]:
        require(len(item) == 2, "expected task and transition indexes")
    for states, steps in [(1, 200), (200, 1)]:
        partial = flow.flow_explore.explore(model, states, steps)
        require(not partial["complete"] and partial["verdict"] == "budget", "partial proof")
    changed = deepcopy(report)
    changed["witness"].pop()
    refuse("", flow.flow_explore.replay, model, changed)


def check_boundaries(trace):
    model, report = trace["model"], trace["report"]
    states, steps = report["states"], report["steps"]
    explore = flow.flow_explore.explore
    require(explore(model, states, steps) == report, "exact budgets changed the proof")
    for a, b in ((states - 1, steps), (states, steps - 1)):
        outcome = explore(model, a, b)
        require(outcome["verdict"] == "budget" and not outcome["complete"],
                "incomplete coverage accepted")


def check_drift(opts, trace):
    raw = opts.source.read_bytes()
    altered = opts.scratch / "capacity.spx"
    altered.write_bytes(raw.replace(b"_ab_1", b"_ab_2").replace(b"_ba_1", b"_ba_2"))
    require(altered.read_bytes() != raw, "missing capacity edit")
    changed = SimpleNamespace(**vars(opts))
    changed.source = altered
    refuse("stale", execute, changed)
    changed.source = opts.source
    changed.max_steps -= 1
    refuse("stale", execute, changed)
    # Re-sealing a false verdict is insufficient even when all other fields match.
    changed = deepcopy(trace)
    changed.pop("digest")
    changed["report"]["verdict"] = "verified"
    changed["digest"] = digest(encode(changed))
    opts.trace.write_bytes(encode(changed))
    refuse("altered", execute, opts)
    for old, new, cause in [
        (b"send Q_ab_1", b"send Q_ab_2", "inconsistent capacity"),
        (b"send Q_ab_1", b"send Unknown", "unsupported"),
        (b"send Q_ab_1", b"send Close_ba", "only its sender"),
    ]:
        altered.write_bytes(raw.replace(old, new, 1))
        refuse(cause, flow.prove, opts.compiler, altered, opts.scratch, 4096, 65536)


def check(compiler, scratch):
    import json
    results = {}
    for case, verdict in (("exchange", "deadlock"), ("corrected", "verified"),
                          ("join", "deadlock"), ("race", "verified"),
                          ("cycle", "livelock"), ("external", "external")):
        opts = SimpleNamespace(mode="flow-check", source=HERE / "flows" / f"{case}.spx",
                               trace=scratch / f"{case}.json", compiler=compiler,
                               scratch=scratch, max_states=4096, max_steps=65536)
        summary = execute(opts)
        require(summary["verdict"] == verdict, f"{case}: {summary}")
        opts.mode = "flow-replay"
        repeated = execute(opts)
        require(repeated["replayed"] and repeated["digest"] == summary["digest"], "replay")
        trace = json.loads(opts.trace.read_bytes())
        if case == "exchange":
            check_model(trace)
            check_drift(opts, trace)
        elif case == "corrected":
            check_boundaries(trace)
        elif case == "join":
            waits = [wait for entry in summary["blocked"] for wait in entry["waits"]]
            require(any(w["kind"] == "join" and w["depends_on"] == "alice"
                        and w["span"]["line"] == 35 for w in waits), "missing join dependency")
            require(any(entry["kind"] == "orphan" for entry in summary["blocked"]),
                    "unread send not reported")
        elif case == "race":
            require(summary["cancellation_races"] > 1, "cancellation never raced")
        elif case == "cycle":
            require(summary["cycle_start"] is not None, "missing cycle")
            changed = deepcopy(trace["report"])
            changed["cycle_start"] = len(changed["witness"])
            refuse("cycle", flow.flow_explore.replay, trace["model"], changed)
        elif case == "external":
            require(not summary["complete"], "host treated as known")
        results[case] = summary
    print(encode(results).decode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        check(args.compiler, Path(root))
