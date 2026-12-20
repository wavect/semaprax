"""Command line: foreign-path view, target-effect summary, or an explicit receipt.

Run from ``benchmarks/cross-language-v1``. ``foreign`` and ``effects`` are
read-only and never execute a compiled program; ``observe`` does, and only when
explicitly invoked. Refusals print ``refused: <code>: <detail>`` and exit 1.
"""
from __future__ import annotations

import argparse
import json
import pathlib
import sys

from . import effect_diff, foreign_path, observe
from .compiler import Compiler
from .core import ReviewRefusal, parse_json, read_held


def _request(path: str) -> dict:
    """Load a request; relative paths resolve against the request file."""
    base = pathlib.Path(path).resolve().parent
    doc = parse_json(read_held(path), path)
    for key in ("source", "assumptions", "binding", "law09_report"):
        if isinstance(doc.get(key), str):
            doc[key] = str((base / doc[key]).resolve())
    return doc


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="boundary_review")
    parser.add_argument("--compiler", required=True, help="explicit semaprax binary")
    sub = parser.add_subparsers(dest="command", required=True)
    f = sub.add_parser("foreign")
    f.add_argument("--request", required=True)
    f.add_argument("--candidate-request")
    f.add_argument("--policy", help="JSON host policy to evaluate against the view")
    e = sub.add_parser("effects")
    e.add_argument("--base", required=True)
    e.add_argument("--candidate", required=True)
    e.add_argument("--entry", action="append", required=True)
    e.add_argument("--receipt", action="append", default=[])
    e.add_argument("--full", action="store_true", help="print complete evidence too")
    o = sub.add_parser("observe")
    o.add_argument("--source", required=True)
    o.add_argument("--target", choices=("interpreter", "native"), required=True)
    o.add_argument("--broken-pipe", action="store_true")
    args = parser.parse_args(argv)
    try:
        compiler = Compiler(args.compiler)
        if args.command == "foreign":
            view = foreign_path.review(compiler, _request(args.request))
            out: dict = {"view": view}
            if args.candidate_request:
                candidate = foreign_path.review(compiler, _request(args.candidate_request))
                out = {"base": view, "candidate": candidate,
                       "diff": foreign_path.diff_assumptions(view, candidate)}
            if args.policy:
                policy = parse_json(read_held(args.policy), args.policy)
                out["policy"] = foreign_path.evaluate_policy(view, policy)
        elif args.command == "effects":
            receipts = [parse_json(read_held(r), r) for r in args.receipt]
            evidence = effect_diff.review_effects(
                compiler, {"base": args.base, "candidate": args.candidate,
                           "entrypoints": args.entry}, receipts)
            out = {"summary": effect_diff.summarize(evidence)}
            if args.full:
                out["evidence"] = evidence
        else:
            out = observe.observe(compiler, pathlib.Path(args.source), args.target,
                                  "broken_pipe" if args.broken_pipe else "pipe")
    except ReviewRefusal as refusal:
        print(f"refused: {refusal}", file=sys.stderr)
        return 1
    json.dump(out, sys.stdout, indent=2, sort_keys=True)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
