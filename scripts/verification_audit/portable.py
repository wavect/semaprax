#!/usr/bin/env python3
"""Compare checked named scalar tests across the local production backends."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import matrix as m  # noqa: E402

b, check, review = m.b, m.check, m.review
require = m.require
MAX_CASES = 16


def audit(compiler, source_path, scratch, clang, node, requested, listing=False):
    require(
        all(p.is_absolute() for p in (compiler, source_path, scratch, clang, node)),
        "absolute paths required",
    )
    require(
        scratch.is_dir()
        and len(requested) <= MAX_CASES
        and len(set(requested)) == len(requested),
        "invalid selection",
    )
    source = review.read(source_path, review.MAX_SOURCE)
    files = {
        "compiler": compiler,
        "driver": Path(__file__).resolve(),
        "matrix": Path(m.__file__).resolve(),
        "backends": Path(b.__file__).resolve(),
    }
    for key, path in (("clang", clang), ("node", node)):
        if path.is_file() and os.access(path, os.X_OK):
            files[key] = path
    pins = {k: m.regression.file_digest(v) for k, v in files.items()}
    backend_pins = m.tools(compiler, clang, node)
    with tempfile.TemporaryDirectory(dir=scratch) as directory:
        work = Path(directory)
        snapshot = m.wrap(source, "0")
        require(len(snapshot) <= review.MAX_SOURCE, "snapshot too large")
        probe = work / "probe.spx"
        probe.write_bytes(snapshot)
        accepted = check.check_output(
            *check.run_command([compiler, "check", "probe.spx", "--json"], work),
            snapshot,
        )
        require(accepted["status"] == "accepted", "source refused")
        code, graph, err = check.run_command(
            [compiler, "graph", "probe.spx"], work, review.MAX_GRAPH
        )
        require(code == 0 and not err, "graph refused")
        inv, nodes = check.inventory(
            graph, snapshot, pins["compiler"], accepted["revision"]
        )
        require(
            inv["status"] == "complete"
            and all(b.ENTRY not in n["calls"] for n in nodes.values()),
            "invalid standalone module",
        )
        eligible = {
            k: n
            for k, n in nodes.items()
            if k != b.ENTRY
            and n["persistent"] is True
            and not n["effects"]
            and n["name"].startswith("test_")
            and re.fullmatch(r"[a-zA-Z_][a-zA-Z_0-9]*", n["name"])
            and n["return_type_id"] == "i64"
            and not n["params"]
        }
        require(
            len(eligible) <= MAX_CASES and all(x in eligible for x in requested),
            "invalid test identity",
        )
        selected = sorted(requested or eligible)
        rows = []
        if not listing:
            require(bool(selected), "empty test selection")
            for index, key in enumerate(selected):
                case_dir = work / str(index)
                case_dir.mkdir()
                path = case_dir / "case.spx"
                path.write_bytes(m.wrap(source, eligible[key]["name"] + "()"))
                result = b.audit(compiler, path, case_dir, clang, node)
                require(
                    result["tools"] == backend_pins
                    and result["source"]
                    == review.digest(m.wrap(source, eligible[key]["name"] + "()")),
                    "backend binding changed",
                )
                lanes = result["lanes"]
                decision = result["decision"]
                passed = decision == "agreed_return" and all(
                    lanes[lane]["outcome"].get("returned") == "0" for lane in b.LANES
                )
                rows.append(
                    {
                        "id": key,
                        "passed": passed,
                        "decision": decision,
                        "lanes": lanes,
                        "wrapper": result["source"],
                        "graph": result["graph"],
                        "revision": result["revision"],
                    }
                )
        require(
            review.read(source_path, review.MAX_SOURCE) == source
            and all(m.regression.file_digest(p) == pins[k] for k, p in files.items())
            and m.tools(compiler, clang, node) == backend_pins,
            "source or tool drift",
        )
    counts = {
        "passed": sum(r["passed"] for r in rows),
        "failed": sum(not r["passed"] and r["decision"] != "incomplete" for r in rows),
        "incomplete": sum(r["decision"] == "incomplete" for r in rows),
        "total": len(rows),
    }
    targets = {}
    for lane in b.LANES:
        counts_lane = {"passed": 0, "failed": 0, "incomplete": 0}
        for row in rows:
            item = row["lanes"][lane]
            if item["status"] != "observed":
                counts_lane["incomplete"] += 1
            elif item["outcome"].get("returned") == "0":
                counts_lane["passed"] += 1
            else:
                counts_lane["failed"] += 1
        targets[lane] = counts_lane
    return {
        "schema": "semaprax.portable-suite.v1",
        "authority": "none",
        "source": review.digest(source),
        "graph": review.digest(graph),
        "revision": accepted["revision"],
        "tools": pins,
        "backend_tools": backend_pins,
        "counts": counts,
        "target_counts": targets,
        "available": sorted(eligible),
        "selected": selected if not listing else [],
        "cases": rows,
        "passed": None if listing else all(r["passed"] for r in rows),
    }


def summary(result):
    fields = {"cases": result["counts"], **result["target_counts"]}
    counts = [
        f"{name} {t['passed']}/{t['failed']}/{t['incomplete']}"
        for name, t in fields.items()
    ]
    return ("pass/fail/incomplete " + " ".join(counts) + "\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "clang", "node"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--case", action="append", default=[])
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--strict", action="store_true")
    projection = parser.add_mutually_exclusive_group()
    projection.add_argument("--brief", action="store_true")
    projection.add_argument("--summary", action="store_true")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        require(
            not (args.list and (args.case or args.strict or args.summary)),
            "invalid list options",
        )
        if args.verify:
            require(args.verify.is_absolute(), "absolute receipt path required")
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = audit(
            args.compiler,
            args.source,
            args.scratch,
            args.clang,
            args.node,
            args.case,
            args.list,
        )
        raw = review.encode(result)
        require(len(raw) <= review.MAX_REPORT, "report too large")
        if args.verify:
            require(
                prior == review.read(args.verify, review.MAX_REPORT) == raw,
                "receipt mismatch",
            )
        if args.brief:
            raw = review.encode(
                {
                    "schema": "semaprax.portable-suite-brief.v1",
                    "authority": "none",
                    "passed": result["passed"],
                    "available": result["available"],
                    "selected": result["selected"],
                    "counts": result["counts"],
                    "target_counts": result["target_counts"],
                    "failures": [
                        {
                            "id": row["id"],
                            "decision": row["decision"],
                            "lanes": {
                                k: v
                                for k, v in row["lanes"].items()
                                if v["status"] != "observed"
                                or v["outcome"].get("returned") != "0"
                            },
                        }
                        for row in result["cases"]
                        if not row["passed"]
                    ],
                    "evidence": review.digest(raw),
                }
            )
        if args.summary:
            raw = summary(result)
        sys.stdout.buffer.write(raw)
        if args.list or result["passed"]:
            return 0
        if result["counts"]["failed"] or any(
            t["failed"] for t in result["target_counts"].values()
        ):
            return 1
        return 1 if args.strict else 3
    except (
        ValueError,
        OSError,
        TypeError,
        KeyError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"portable suite refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
