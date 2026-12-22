"""Reproduce the higher-order boundary experiment using live SEMAPRAX trials."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

import tiktoken

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "scripts/graph_review"))
import pair_trials as pair
import pair_coverage
import trial_map
from regression import require
import review


SOURCE = b"""module demo;

@id("demo.flags")
fn flags(a: bool, b: bool, c: bool) -> i64
    ensures result == 0
{
    if !a && b && c { 1 } else { 0 }
}

@id("demo.wide")
fn wide(a: i64, b: i64, c: i64, d: i64) -> i64
    ensures result == a
{
    a
}

@id("app.main")
fn main() -> i64
{
    0
}
"""


def measure(compiler, scratch):
    require(tiktoken.__version__ == "0.12.0", "tokenizer version")
    counters = {
        name: tiktoken.get_encoding(name) for name in ("cl100k_base", "o200k_base")
    }

    def cost(raw):
        return {
            "bytes": len(raw),
            **{
                name: len(enc.encode_ordinary(raw.decode()))
                for name, enc in counters.items()
            },
        }

    def tools():
        return {
            p.name: review._file_digest(p)
            for p in (
                Path(__file__),
                Path(pair_coverage.__file__),
                Path(trial_map.__file__),
            )
        }

    drivers = tools()
    pins = {}
    results = []
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        path = Path(root) / "probe.spx"
        path.write_bytes(SOURCE)
        for strength in (2, 3, 4):
            full = pair.generate(
                compiler, path, Path(root), packed=True, strength=strength
            )
            current = {
                key: full[key] for key in ("source", "graph", "compiler", "tools")
            }
            require(
                (not pins or current == pins) and path.read_bytes() == SOURCE,
                "input drift",
            )
            pins = current
            raw = review.encode(full)
            short = pair.render(full, True, review.MAX_REPORT, raw)
            packed = trial_map.render(full)
            doc = json.loads(packed)
            require(
                doc.get("strength", 2) == strength
                and doc["receipt"]
                == json.loads(short)["receipt"]
                == review.digest(raw),
                "receipt drift",
            )
            outcomes = {}
            for row, item in zip(full["rows"], doc["rows"], strict=True):
                key, status, count, signature, digits = item
                require(
                    [key, status, count]
                    == [row["id"], row["status"], len(row["trials"])],
                    "row drift",
                )
                states = trial_map.unpack(signature, digits, strength)
                for target, (assignments, state, hit) in zip(
                    row["targets"], states, strict=True
                ):
                    require(
                        review.encode(assignments) == review.encode(target["target"])
                        and state == target["status"]
                        and hit == bool(target["covered_by"]),
                        "target drift",
                    )
                failures = [
                    t["arguments"]
                    for t in row["trials"]
                    if t["outcome"]["kind"] != "returned"
                ]
                outcomes[key] = dict(
                    status=status,
                    executions=count,
                    covered=sum(hit for _, _, hit in states),
                    targets=len(states),
                    failures=failures,
                )
            flags, wide = outcomes["demo.flags"], outcomes["demo.wide"]
            counts = pair_coverage.summarize(
                next(r for r in full["rows"] if r["id"] == "demo.wide"), strength
            )
            require(counts["covered"] == wide["covered"], "independent recount drift")
            require(
                flags["failures"]
                == ([] if strength == 2 else [["false", "true", "true"]]),
                "unexpected flag result",
            )
            require(
                wide["executions"] == 16
                and wide["status"] == "incomplete"
                and wide["targets"] == {2: 171, 3: 671, 4: 1296}[strength],
                "wide budget drift",
            )
            results.append(
                dict(
                    strength=strength,
                    status=full["status"],
                    rows=outcomes,
                    wide_accounting=counts,
                    receipt=doc["receipt"],
                    compact=cost(short),
                    coverage_map=cost(packed),
                )
            )
    require(drivers == tools(), "driver drift")
    return review.encode(
        {
            "schema": "semaprax.interaction-cost.v1",
            "drivers": drivers,
            "inputs": pins,
            "results": results,
        }
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    require(
        args.compiler.is_absolute()
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute paths required",
    )
    tempfile.tempdir = str(args.scratch)
    raw = measure(args.compiler, args.scratch)
    if args.verify:
        require(review.read(args.verify, review.MAX_REPORT) == raw, "capture drift")
    sys.stdout.buffer.write(raw)
