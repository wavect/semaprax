"""Alternate the pinned first server with the current one on identical input."""

import argparse
import importlib.util
import json
from pathlib import Path
import statistics
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("lane", HERE / "measure.py")
lane = importlib.util.module_from_spec(spec)
spec.loader.exec_module(lane)
require = lane.require
BASE = "ceb6cca72c5d97aba39e23eefda677fb75a1c684"


def compare(compiler, previous, scratch):
    lane.r.resident.regular(compiler)
    lane.r.resident.regular(previous)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch")
    current = lane.ROOT / "scripts/editor_lsp"
    files = dict(
        driver=Path(__file__).resolve(),
        helper=Path(lane.__file__),
        compiler=compiler,
        python=Path(sys.executable),
        resident=Path(lane.r.resident.__file__),
    )
    for prefix, folder in (("current", current), ("previous", previous.parent)):
        for name in ("server", "positions", "projection", "wire", "worker", "actions"):
            files[prefix + "_" + name] = folder / (name + ".py")
    files["current_session"] = current / "session.py"
    files["previous_resident"] = previous.parent.parent / "check_edits/resident.py"
    pins = {k: lane.m.ladder.file_sha(v) for k, v in files.items()}
    old = json.loads((HERE / "baseline.json").read_bytes())
    require(
        old["commit"] == BASE
        and {k: v for k, v in pins.items() if k.startswith("previous_")}
        == old["hashes"],
        "unexpected baseline",
    )
    states, _ = lane.f.history("semaprax")
    timing = {"previous": [], "current": []}
    diagnostics = None
    with lane.directory(scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        for n in range(6):
            order = list(timing)
            if n % 2:
                order.reverse()
            for variant in order:
                stream, times, _, _, replies = lane.run_lane(
                    "incremental",
                    compiler,
                    None,
                    work,
                    env,
                    states,
                    previous=previous if variant == "previous" else None,
                )
                require(len(times) == 32 and len(replies) == 34, "truncated run")
                if diagnostics is None:
                    diagnostics = replies[1:-1]
                require(replies[1:-1] == diagnostics, "diagnostic drift")
                timing[variant].append(times[0])
    require(
        pins == {k: lane.m.ladder.file_sha(v) for k, v in files.items()}, "tool drift"
    )
    return dict(
        schema="semaprax.editor-startup.v1",
        commit=BASE,
        tools=pins,
        first_ns=timing,
        median_first_ns={k: statistics.median(v) for k, v in timing.items()},
        diagnostics=[lane.m.sha(reply) for reply in diagnostics],
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "previous", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            compare(args.compiler, args.previous, args.scratch),
            sort_keys=True,
            indent=2,
        )
    )
