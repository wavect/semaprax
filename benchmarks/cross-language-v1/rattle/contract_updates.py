"""Cross-check result challenges against the compiler on a complete four-input domain."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parents[2] / "scripts/verification_audit"))
from repair_context.common import TokenCounter  # noqa: E402
import boundary_delta as delta  # noqa: E402

require, review = delta.require, delta.review
SOURCE = b"""module bounds;

@id("wide.edge")
fn edge(x: i64) -> i64
    requires x >= 0
    requires x <= 3
    ensures result == x
{
    x
}

@id("app.main")
fn main() -> i64 { 0 }
"""


def compiler_counts(compiler, path, snapshot):
    command = [
        compiler,
        "properties",
        path.name,
        "--guided",
        "wide.edge",
        "--max-cases",
        "4",
        "--mutate-results",
        "--strict",
    ]
    code, raw, err = delta.pairs.check.run_command(command, path.parent, 65536)
    require(not err and code in (0, 3), "mutation command failed")
    data = review.decode(raw, 65536)
    require(
        data["schema"] == "semaprax.property-mutations.v1"
        and data["authority"] == "none"
        and data["source_sha256"] == snapshot["guided"]["source_sha256"]
        and data["revision"] == snapshot["guided"]["revision"]
        and data["stable_id"] == "wide.edge"
        and data["complete"] is True
        and data["passed"] == 4
        and data["total"] == "4",
        "wrong mutation baseline",
    )
    counts = data["mutations"]
    require(
        counts["probe_limit"] is False
        and counts["inconclusive"] == 0
        and code == (3 if counts["survived"] else 0),
        "incomplete mutation evidence",
    )
    return {k: counts[k] for k in ("attempted", "survived", "rejected")}


def measure(compiler, scratch):
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        old, new = work / "before.spx", work / "after.spx"
        old.write_bytes(SOURCE)
        new.write_bytes(SOURCE.replace(b"result == x", b"result >= x"))

        def run():
            return delta.audit(
                compiler, old, new, work, "wide.edge", 4, challenge_results=4096
            )

        report = run()
        wire = review.encode(report)
        require(
            report["decision"] == "weakened" and report["counts"]["same_return"] == 4,
            "unexpected observed calls",
        )
        detail = report["challenges"]
        require(
            detail["skipped"] == 0
            and detail["counts"]["new_permission"] == 8
            and detail["counts"]["both_reject"] == 14
            and detail["attempted"] == 22,
            "unexpected result pool",
        )
        observed = {}
        for label, path in (("before", old), ("after", new)):
            counts = compiler_counts(compiler, path, report[label])
            rejected = sum(t[label]["status"] == "rejected" for t in detail["trials"])
            require(
                counts == dict(attempted=22, survived=22 - rejected, rejected=rejected),
                "graph and compiler substitution counts differ",
            )
            observed[label] = counts
        require(wire == review.encode(run()), "comparison replay drift")
        brief = delta.brief(report, wire, 3072)
        view = json.loads(brief)
        require(
            len(brief) <= 3072
            and view["omitted"] == 0
            and len(view["examples"]) == 8
            and view["evidence"] == review.digest(wire),
            "missing evidence",
        )
    tokenizer = TokenCounter()
    return dict(
        compiler_mutations=observed,
        responses={
            name: dict(bytes=len(data), o200k_base=tokenizer.count(data, "o200k_base"))
            for name, data in (("full", wire), ("brief", brief))
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    if not args.compiler.is_absolute() or not args.scratch.is_absolute():
        parser.error("absolute paths required")
    print(json.dumps(measure(args.compiler, args.scratch), sort_keys=True))
