"""Measure the first handoff, then replay fixed later messages for both routes.

Only the benchmark's own two repair attempts run, once each per workload.
The same route is kept throughout. Later costs never inform the sender.
"""

import argparse
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parents[2] / "scripts/source_lines")]
import text_exchange as exchange  # noqa: E402
import handoff  # noqa: E402

ROUTES = ("raw", "text1")
VOCABS = exchange.PINNED_TOKENIZERS
METRICS = ("bytes", *VOCABS)


def charge(data, counter):
    return dict(bytes=len(data), sha256=exchange.sha256(data),
                **{name: counter.count(data, name) for name in VOCABS})


def study(compiler, work, counter, steps):
    files = exchange.wire({"app": exchange.source(steps, "x")})
    frames = handoff.alternatives(files, exchange.TASK, compiler, work)
    exchange.require(len(frames) == len(ROUTES), "fixture lacks both alternatives")
    selected = {
        name: ROUTES[frames.index(handoff.choose(frames, counter, name))]
        for name in VOCABS
    }

    # Only now generate the failed edit, retry and replies. The prior study
    # split instruction and initial files. Replace both by one complete frame.
    replay = exchange.replay(compiler, work, counter, steps)
    routes = {}
    for route, frame in zip(ROUTES, frames, strict=True):
        messages = replay[route]["messages"].copy()
        instruction, initial = json.loads(frame)
        for key, part in (("instruction", instruction), ("initial", initial)):
            exchange.require(messages.pop(key) == charge(exchange.wire(part), counter),
                             f"{route} {key} drift")
        messages = {"handoff": charge(frame, counter), **messages}
        totals = {k: sum(row[k] for row in messages.values()) for k in METRICS}
        routes[route] = dict(messages=messages, totals=totals)

    choices = {}
    for name, picked in selected.items():
        cold = {k: routes[k]["messages"]["handoff"][name] for k in ROUTES}
        full = {k: routes[k]["totals"][name] for k in ROUTES}
        hindsight = min(ROUTES, key=full.get)
        exchange.require(picked == min(ROUTES, key=cold.get), "incorrect initial choice")
        choices[name] = dict(
            selected=picked, cold_tie=cold["raw"] == cold["text1"],
            selected_cold=cold[picked], selected_full=full[picked],
            hindsight=hindsight, full_tie=full["raw"] == full["text1"],
            missed_tokens=full[picked] - full[hindsight],
        )
    return dict(steps=steps, choices=choices, routes=routes, replies=replay["replies"])


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    exchange.require(args.compiler.is_absolute() and args.scratch.is_absolute(), "use absolute paths")
    counter = exchange.TokenCounter()
    paths = dict(compiler=args.compiler, sender=Path(handoff.__file__),
                 replay=Path(exchange.__file__), driver=Path(__file__))

    def snapshot():
        return {key: exchange.file_sha256(path) for key, path in paths.items()}

    inputs = snapshot()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        cases = [study(args.compiler, Path(root), counter, n) for n in (1, 16, 32)]
    exchange.require(snapshot() == inputs, "input drift")
    print(json.dumps(dict(schema="semaprax.cold-handoff.v1", sha256=inputs,
                          tokenizers=[counter.identity(k) for k in VOCABS],
                          tie_break="raw", cases=cases), indent=1, sort_keys=True))


if __name__ == "__main__":
    main()
