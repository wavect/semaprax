"""Run a nonempty selection of pinned guide examples through the interpreter."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import search  # noqa: E402

sys.path.insert(0, str(HERE.parent / "verification_audit"))
import check as audit  # noqa: E402

require = search.require
GUIDE = "sha256:aae7f925e723d64913b34d065123c22ba9543353faa239616551c5b823b9daf5"
# Fence ordinal, exact UTF-8 bytes and expected i64 computed independently.
CASES = {
    "hello": (
        0,
        "8c2d3ad9cb5fb2f2bf001f10acb67ee59be7efeb86220198019695d4e5e71d9d",
        42,
    ),
    "convert": (
        1,
        "e2374f5111946d54bc7956aa9940f855b31626dd108075aa45446735bbeadfed",
        10 * 10 // 4,
    ),
    "recursion": (
        3,
        "ae069fb5138e8ee40bca786a9347e55ad07cb06b03c0ab6e3cee42b938328764",
        sum(range(11)),
    ),
    "data": (
        4,
        "7129ec4d76103b5aa08857110b0deb6ee1d23680520ab8e57df349a463fa7fc3",
        (1 + 1) * 10 + (1 + 1) + 4 + 8 // 2,
    ),
    "rules": (5, "ba45ce489b5ae30a8db755ac68dd90dece60a4912047999136fe08027e1d71ca", 2),
    "static_text": (
        8,
        "fd07713b2d1aa04b3cd66d66a1b9acb52bd7db070ecf934d430fc60bccbee6ce",
        len("é\0".encode()),
    ),
    "buffer": (
        10,
        "de311b3ca0cac7f5a9abe4fc1df074881d8091a5f2fd5d9485a1bab6227a76b1",
        0,
    ),
    "buffer_loop": (
        11,
        "a6a37a54ade69afbaadbc36f30904f2a49e2d49dfd7896ebee4c00490856b56b",
        0,
    ),
    "tally": (
        15,
        "1cee189f975622ef906d7315d915526990b6e1316c8d63669bae68b5dedc0968",
        "b a c a".split().count("a"),
    ),
    "constructor": (
        16,
        "0b09c766cad0b9c45fd3474c82294190300b1e44e4df5c20eb80d8105b158696",
        42,
    ),
    "vec": (
        17,
        "2068f60ba2d5c82e0abbdbf1ef56dab6b5cb3604527d9b5c05d7120594f9d287",
        sum((10, 32)),
    ),
}
MAX_REPORT = 8192


def select(guide, names):
    require(
        0 < len(names) <= len(CASES)
        and len(set(names)) == len(names)
        and all(name in CASES for name in names),
        "unknown, missing or duplicate case",
    )
    require(search.digest(guide) == GUIDE, "guide drift")
    rows = search.extract(guide)
    selected = {}
    for name in names:
        ordinal, pin, _ = CASES[name]
        require(ordinal < len(rows), "missing example")
        row = rows[ordinal]
        source = row["source"].encode()
        require(
            row["ordinal"] == ordinal
            and row["expected"] is None
            and search.digest(source) == "sha256:" + pin,
            "example drift",
        )
        selected[name] = source
    require(len(set(selected.values())) == len(names), "repeated source")
    return selected


def compact(data):
    return json.dumps(data, separators=(",", ":"), allow_nan=False).encode()


def expected_wire(source, revision, value, steps):
    """Build the complete expected v1 wire. Only the step count is observed."""
    schema = "semaprax.interpret.v1"
    framed = audit.regression.framed
    require(type(steps) is int and 0 < steps <= 1_000_000, "invalid fuel")
    require(re.fullmatch("sha256:[0-9a-f]{64}", revision), "invalid revision")
    payload = dict(
        schema=schema,
        source=dict(
            path="probe.spx",
            revision=revision,
            sha256=framed(b"semaprax.interpret.source.v1", source),
        ),
        function=dict(stable_id="app.main", name="main"),
        arguments=[],
        limits=dict(max_bytes=65536, max_steps=1_000_000),
        fuel=dict(steps_used=steps, budget=1_000_000, exhausted=False),
        outcome=dict(kind="returned", type="i64", value=str(value)),
        nonclaims=[
            "no_jit_aot_or_cranelift",
            "no_incremental_persistence",
            "no_hot_reload",
            "no_debugger_mapping",
            "no_target_execution",
            "read_only_evaluation_only",
        ],
    )
    raw = compact(payload)
    return (
        compact(
            dict(
                schema=schema,
                digest=framed(b"semaprax.interpret.payload.v1", raw),
                bytes=len(raw),
                payload=payload,
            )
        )
        + b"\n"
    )


def evaluate(compiler, work, name, source):
    path = work / "probe.spx"
    path.write_bytes(source)
    checked = audit.check_output(
        *audit.run_command(
            [str(compiler), "check", "probe.spx", "--json"], work, 65536
        ),
        source,
    )
    require(
        checked["status"] == "accepted" and path.read_bytes() == source, "check failed"
    )
    code, wire, err = audit.run_command(
        [str(compiler), "interpret", "probe.spx", "--function", "app.main"], work, 65536
    )
    require(
        code == 0 and not err and path.read_bytes() == source,
        "interpreter refused or source drift",
    )
    steps = audit.parse_json(wire.decode())["payload"]["fuel"]["steps_used"]
    _, _, expected = CASES[name]
    require(
        wire == expected_wire(source, checked["revision"], expected, steps),
        "unexpected interpreter observation",
    )
    return dict(
        case=name,
        source=search.digest(source),
        i64=expected,
        steps=steps,
        wire=search.digest(wire),
    )


def tools():
    files = (
        __file__,
        search.__file__,
        audit.__file__,
        audit.regression.__file__,
        audit.review.__file__,
    )
    return search.digest(
        search.encode(
            {Path(p).name: search.file_digest(Path(p).resolve()) for p in files}
        )
    )


def read_guide(compiler, work):
    code, guide, err = audit.run_command(
        [str(compiler), "help", "language", "all"], work, search.MAX_GUIDE
    )
    require(code == 0 and not err, "guide unavailable")
    return guide


def generate(compiler, scratch, names):
    require(
        scratch.is_absolute() and scratch.is_dir(),
        "absolute scratch directory required",
    )
    binary, drivers = search.file_digest(compiler), tools()
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        guide = read_guide(compiler, work)
        suite = select(guide, names)
        results = [
            evaluate(compiler, work, name, source) for name, source in suite.items()
        ]
        require(names and [r["case"] for r in results] == names, "partial coverage")
        require(
            guide == read_guide(compiler, work)
            and binary == search.file_digest(compiler)
            and drivers == tools(),
            "input drift",
        )
    return search.encode(
        dict(
            schema="semaprax.guide-oracle.v1",
            authority="none",
            compiler=binary,
            tools=drivers,
            guide=GUIDE,
            requested=names,
            results=results,
        )
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    suite = parser.add_mutually_exclusive_group(required=True)
    suite.add_argument("--all", action="store_true", help="run every pinned case")
    suite.add_argument("--case", choices=CASES, action="append")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        read = audit.review.read
        prior = read(args.verify, MAX_REPORT) if args.verify else None
        wire = generate(
            args.compiler, args.scratch, list(CASES) if args.all else args.case
        )
        require(len(wire) <= MAX_REPORT, "receipt limit")
        require(
            prior is None or prior == wire == read(args.verify, MAX_REPORT),
            "stale receipt",
        )
        sys.stdout.buffer.write(wire)
    except (
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        OSError,
        subprocess.SubprocessError,
    ) as exc:
        print("guide oracle refused:", exc, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
