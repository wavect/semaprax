"""Reproduce the full boundary campaign and compare it to an independent grid."""

import argparse
from itertools import product
from pathlib import Path
import sys
import tempfile

import tiktoken

sys.path.insert(0, str(Path(__file__).resolve().parent))
import interaction_trial as fixture  # noqa: E402
import pair_campaign as campaign  # noqa: E402

review, require = campaign.review, campaign.require


def summarize(raw, compact):
    result = review.decode(raw, review.MAX_REPORT)
    require(result["source"] == review.digest(fixture.SOURCE), "wrong fixture")
    require(
        result["status"] == "failure" and result["authority"] == "none", "wrong status"
    )
    require(
        compact == campaign.render(result, True, review.MAX_REPORT, raw),
        "compact mismatch",
    )
    rows = result["rows"]
    require(
        [row["id"] for row in rows] == ["app.main", "demo.flags", "demo.wide"],
        "function inventory",
    )
    ints = ("-9223372036854775808", "-1", "0", "1", "9223372036854775807")
    for row, vectors, count in zip(
        rows,
        [[()], product(("false", "true"), repeat=3), product(ints, repeat=4)],
        [1, 27, 1296],
        strict=True,
    ):
        require(
            row["target_counts"]
            == dict(grid_feasible=count, grid_excluded=0, grid_unknown=0),
            "coverage drift",
        )
        for trial, args in zip(row["trials"], vectors, strict=True):
            require(
                trial["arguments"] == list(args) and trial["screening"] == "feasible",
                "vector drift",
            )
            outcome = trial["outcome"]
            if args == ("false", "true", "true"):
                require(
                    outcome["kind"] == "failed"
                    and outcome["status"]["domain_id"] == "semaprax.contract.v1"
                    and outcome["status"]["code"] == 2,
                    "wrong failure",
                )
            else:
                value = args[0] if len(args) == 4 else "0"
                require(
                    outcome == dict(kind="returned", type="i64", value=value),
                    "wrong return",
                )
    require(tiktoken.__version__ == "0.12.0", "tokenizer version")

    def cost(data):
        return dict(
            bytes=len(data),
            **{
                name: len(tiktoken.get_encoding(name).encode_ordinary(data.decode()))
                for name in ("cl100k_base", "o200k_base")
            },
        )

    return dict(
        schema="semaprax.boundary-cost.v1",
        authority="none",
        source=result["source"],
        compiler=result["compiler"],
        tokenizer=tiktoken.__version__,
        driver=review._file_digest(Path(__file__).resolve()),
        costs=dict(full=cost(raw), compact=cost(compact)),
        summary=review.decode(compact),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    require(
        args.compiler.is_absolute() and args.scratch.is_absolute(),
        "absolute paths required",
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        path = Path(root) / "case.spx"
        path.write_bytes(fixture.SOURCE)
        first = campaign.generate(args.compiler, path, Path(root))
        raw = campaign.render(first, False, review.MAX_REPORT)
        second = campaign.generate(args.compiler, path, Path(root))
        compact = campaign.render(second, True, review.MAX_REPORT, raw)
        sys.stdout.buffer.write(review.encode(summarize(raw, compact)))


if __name__ == "__main__":
    main()
