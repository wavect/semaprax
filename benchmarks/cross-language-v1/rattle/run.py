"""CLI: qualify | recount | latency | compare | time. Prints canonical JSON."""
from __future__ import annotations

import argparse
import pathlib
import sys

if __package__ in (None, ""):
    sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

from rattle.common import EvidenceError, canonical, load, receipt_bytes, require, sha256  # noqa: E402
from rattle import latency, qualify, recount  # noqa: E402


def _time(spec_path: str) -> dict:
    spec, _ = load(spec_path)
    for f in ("argv", "cwd", "env", "timeout_s", "milestones", "repeats",
              "route", "project", "edit", "warmth"):
        require(f in spec, "missing_field", f"timing spec: {f}")
    require(isinstance(spec["repeats"], int) and spec["repeats"] >= 1, "bad_repeats")
    samples = [latency.timed_run(spec["argv"], cwd=spec["cwd"], env=spec["env"],
                                 timeout_s=spec["timeout_s"], milestones=spec["milestones"])
               for _ in range(spec["repeats"])]
    return {k: spec[k] for k in ("route", "project", "edit", "warmth")} | {
        "status": "measured", "samples": samples}


def main(argv=None) -> int:
    p = argparse.ArgumentParser(prog="rattle/run.py")
    sub = p.add_subparsers(dest="cmd", required=True)
    q = sub.add_parser("qualify")
    q.add_argument("--evidence")
    q.add_argument("--tasks")
    r = sub.add_parser("recount")
    r.add_argument("trials")
    r.add_argument("--qualification")
    r.add_argument("--qualification-evidence", help="raw input to replay the qualification report")
    sub.add_parser("latency").add_argument("samples")
    c = sub.add_parser("compare")
    c.add_argument("first")
    c.add_argument("second")
    sub.add_parser("time").add_argument("spec")
    args = p.parse_args(argv)
    try:
        if args.cmd == "qualify":
            evidence, digest = load(args.evidence) if args.evidence else (None, None)
            out = qualify.qualify(evidence, digest, tasks_path=args.tasks)
        elif args.cmd == "recount":
            doc, digest = load(args.trials)
            qual = load(args.qualification) if args.qualification else None
            raw = receipt_bytes(args.qualification_evidence) if args.qualification_evidence else None
            out = recount.recount(doc, digest, qualification=qual, qualification_evidence=raw)
        elif args.cmd == "latency":
            doc, digest = load(args.samples)
            out = latency.summarize(doc, digest)
        elif args.cmd == "compare":
            a, b = load(args.first)[0], load(args.second)[0]
            same = canonical(a) == canonical(b)
            sys.stdout.buffer.write(canonical({"identical": same, "first_sha256": sha256(canonical(a)),
                                               "second_sha256": sha256(canonical(b))}))
            return 0 if same else 1
        else:
            out = _time(args.spec)
    except EvidenceError as exc:
        sys.stderr.buffer.write(canonical({"error": exc.code, "detail": str(exc)}))
        return 2
    sys.stdout.buffer.write(canonical(out))
    return 0


if __name__ == "__main__":
    sys.exit(main())
