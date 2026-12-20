"""Compare current editor lanes and six paired, prewarmed server starts."""

import argparse
import importlib.util
import json
from pathlib import Path
import statistics
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "editor", HERE.parent / "editor/measure.py"
)
e = importlib.util.module_from_spec(spec)
spec.loader.exec_module(e)
m = e.m
require = e.require
BASE = "1c01243ea3963fec077919ad7c83bc27b3d09bf1"
MODULES = (
    "server",
    "session",
    "positions",
    "projection",
    "wire",
    "worker",
    "actions",
    "formatting",
    "navigation",
)
PREVIOUS_FILES = tuple("scripts/editor_lsp/" + name + ".py" for name in MODULES) + (
    "scripts/check_edits/resident.py",
)
CURRENT_FILES = MODULES + ("outline",)


def verify_previous(actual, manifest):
    require(
        type(manifest) is dict
        and set(manifest) == {"commit", "hashes"}
        and manifest["commit"] == BASE
        and type(manifest["hashes"]) is dict
        and set(manifest["hashes"]) == set(PREVIOUS_FILES)
        and actual == manifest["hashes"],
        "unexpected previous checkout",
    )


def verify_current(receipt, sources):
    require(
        type(receipt) is dict
        and receipt.get("schema") == "semaprax.editor-latency.v1"
        and receipt.get("source_sha256", {}).get("semaprax")
        == [m.sha(s) for s in sources],
        "current source drift",
    )
    lanes = ("ailang", "semaprax", "incremental", "save_cached")
    require(
        set(receipt.get("wall_ns", {})) == set(lanes)
        and all(
            len(receipt["wall_ns"][lane]) == 4
            and all(len(times) == 32 for times in receipt["wall_ns"][lane])
            for lane in lanes
        ),
        "incomplete current trials",
    )
    hashes = receipt.get("wire_sha256", {})
    require(
        set(hashes) == set(lanes)
        and all(len(hashes[lane]["received"]) == 34 for lane in lanes),
        "incomplete current replies",
    )
    full = hashes["semaprax"]["received"][1:-1]
    incremental = hashes["incremental"]["received"][1:-1]
    require(len(full) == 32 and full == incremental, "current diagnostic drift")
    return incremental


def compare_notifications(replies, expected):
    require(
        len(replies) == 34
        and len(expected) == 32
        and [m.sha(reply) for reply in replies[1:-1]] == expected,
        "paired diagnostic drift",
    )


def run(compiler, ailang, scratch, previous):
    for path in (compiler, ailang):
        e.r.resident.regular(path)
    require(
        previous.is_absolute() and previous.is_dir(), "absolute previous root required"
    )
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    manifest_path = HERE / "previous.json"
    manifest = json.loads(manifest_path.read_bytes())
    files = {
        "driver": Path(__file__).resolve(),
        "editor": Path(e.__file__),
        "compiler": compiler,
        "ailang": ailang,
        "python": Path(sys.executable),
        "previous_manifest": manifest_path,
        "current_resident": e.ROOT / "scripts/check_edits/resident.py",
        "feedback": Path(e.f.__file__),
        "rename": Path(e.r.__file__),
        "session_driver": Path(m.__file__),
        "single": Path(e.r.edits.client.__file__),
    }
    for name in CURRENT_FILES:
        files["current_" + name] = e.ROOT / "scripts/editor_lsp" / (name + ".py")
    for path in PREVIOUS_FILES:
        files["previous_" + path] = previous / path
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    verify_previous({p: pins["previous_" + p] for p in PREVIOUS_FILES}, manifest)
    sources, _ = e.f.history("semaprax")
    require(len(sources) == 32 and len(set(sources)) == 32, "invalid history")
    current = e.run(compiler, ailang, scratch)
    expected = verify_current(current, sources)
    raw = {"previous": [], "current": []}
    original_root = e.ROOT
    try:
        with e.directory(scratch) as root:
            work = Path(root)
            env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
            for i in range(6):
                order = (
                    ("previous", "current") if i % 2 == 0 else ("current", "previous")
                )
                for variant in order:
                    e.ROOT = previous if variant == "previous" else original_root
                    stream, times, elapsed, _, replies = e.run_lane(
                        "incremental", compiler, ailang, work, env, sources
                    )
                    require(len(times) == 32, "incomplete paired timing")
                    compare_notifications(replies, expected)
                    raw[variant].append(
                        dict(first_ns=times[0], frames_ns=times, wall_ns=elapsed)
                    )
    finally:
        e.ROOT = original_root
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    return dict(
        schema="semaprax.outline-startup.v1",
        previous_commit=BASE,
        tools=pins,
        source_sha256=[m.sha(v) for v in sources],
        diagnostics_sha256=expected,
        current_editor=current,
        paired=raw,
        median_first_ns={
            k: statistics.median(v["first_ns"] for v in trials)
            for k, trials in raw.items()
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch", "previous"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.compiler, args.ailang, args.scratch, args.previous),
            sort_keys=True,
            indent=2,
        )
    )
