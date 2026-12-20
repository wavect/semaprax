"""Recompute the non-timing fields of a matched trial with caller-selected tools."""

import argparse
from copy import deepcopy
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare_matched as trial  # noqa: E402

m = trial.m


def observations(report):
    """Discard only the known latency arrays after checking their representation."""
    stable = deepcopy(report)
    m.require(stable["schema"] == "semaprax.ailang-repair-matched.v1", "unknown trial")
    m.require(
        m.identical(stable["repetitions"], trial.REPEATS), "wrong repetition count"
    )
    for case in stable["cases"]:
        for name in ("original", "revised", "ailang"):
            if name == "ailang" and case["kind"] == "bindings":
                continue
            elapsed = case["tools"][name].pop("elapsed_ns")
            m.require(
                type(elapsed) is list
                and len(elapsed) == trial.REPEATS
                and all(type(x) is int and 0 < x < 2**63 for x in elapsed),
                "invalid timing observations",
            )
    return stable


def verify(raw, original, revised, ailang, scratch):
    expected = observations(m.decode(raw))
    refs = dict(
        original=original,
        revised=revised,
        ailang=ailang,
        driver=Path(trial.__file__),
        historical_driver=Path(trial.compare.__file__),
        validator=Path(m.__file__),
    )
    m.require(
        all(path.is_absolute() and path.is_file() for path in refs.values()),
        "invalid tool path",
    )
    # Receipt strings can never provide executable names or arguments.
    m.require(
        m.identical(
            expected["tools"], {name: m.file_sha(path) for name, path in refs.items()}
        ),
        "tool identity changed",
    )
    actual = observations(trial.observe(original, revised, ailang, scratch))
    m.require(m.identical(expected, actual), "matched repair evidence changed")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("receipt", "original", "revised", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    try:
        with args.receipt.open("rb") as f:
            raw = f.read(4 * 1024 * 1024 + 1)
        verify(raw, args.original, args.revised, args.ailang, args.scratch)
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        OSError,
        RecursionError,
    ) as exc:
        print(f"Matched repair replay refused ({type(exc).__name__})", file=sys.stderr)
        return 1
    print("Matched repair results reproduced. Historical timing samples are excluded.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
