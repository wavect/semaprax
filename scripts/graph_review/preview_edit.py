"""Recheck both revisions and explain proof changes without applying edits."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import against
import impact
import proof_delta
import prove_body
import prove_calls
import prove_induction
import prove_templates
import regression
import review
from regression import require


ENGINES = {
    "body": prove_body,
    "calls": prove_calls,
    "induction": prove_induction,
    "templates": prove_templates,
}
EXIT = {"clear": 0, "refuted": 3, "review": 4}


def tools(profile):
    return dict(
        engine=ENGINES[profile].tool_ids(),
        driver=regression.file_digest(Path(__file__).resolve()),
        delta=regression.file_digest(Path(proof_delta.__file__).resolve()),
    )


def snapshot(profile, compiler, path, data, binary, ids):
    report = (
        prove_body.generate(compiler, path, None)
        if profile == "body"
        else ENGINES[profile].generate(compiler, path)
    )
    raw, tool = review.compile_snapshot(compiler, data)
    relation = impact.checked(raw, data, tool) if profile == "body" else None
    return _validate(profile, report, raw, tool, relation, data, binary, ids)


def _body_snapshot(
    compiler, path, data, binary, ids, cache, *, graphs=None, record=None
):
    report, raw, checked = prove_body._generate(
        compiler,
        path,
        None,
        cache,
        session_compiler=binary,
        session_tools=ids["engine"],
        graphs=graphs,
    )
    result = _validate(
        "body", report, raw, report["compiler"], checked, data, binary, ids
    )
    if record is not None:
        record(compiler, binary, data, raw)
    return result


def _validate(profile, report, raw, tool, relation, data, binary, ids):
    graph = review.decode(raw)
    info = report if profile == "body" else report["input"]
    require(
        report["tools"] == ids["engine"]
        and report["authority"] == "none"
        and report["status"] in ("proved", "incomplete", "refuted")
        and info["compiler"] == tool == binary
        and info["graph"] == review.digest(raw)
        and info["source"] == review.digest(data)
        and info["revision"] == graph["revision"],
        "snapshot mismatch",
    )
    return report, graph, relation


def decision(after, counts, relation):
    if after == "refuted" or relation == "breaking":
        return "refuted"
    if (
        after != "proved"
        or relation != "compatible"
        or counts["lost"]
        or counts["removed"]
    ):
        return "review"
    return "clear"


def generate(compiler, before, after, profile):
    return generate_with_relations(compiler, before, after, profile)[0]


def generate_with_relations(compiler, before, after, profile):
    """Keep the two checked contract inventories available to the strength preview."""
    ids = tools(profile)
    binary = regression.file_digest(compiler)
    inputs = [review.read(p, review.MAX_SOURCE) for p in (before, after)]
    left = snapshot(profile, compiler, before, inputs[0], binary, ids)
    right = snapshot(profile, compiler, after, inputs[1], binary, ids)
    report = compare(profile, ids, left, right)
    require(
        regression.file_digest(compiler) == binary
        and tools(profile) == ids
        and [review.read(p, review.MAX_SOURCE) for p in (before, after)] == inputs,
        "input or tool drift",
    )
    return report, left[2], right[2]


def compare(profile, ids, before, after, *, contracts=None):
    old, left, base = before
    new, right, edit = after
    delta = proof_delta.compare(profile, old, left, new, right)
    relation = dict(status="unchecked")
    if profile == "body":
        _, a, x = base
        _, b, y = edit
        relation = against.compare(a, b, x != y, False, cache=contracts)
    return dict(
        schema="semaprax.edit-preview.v1",
        authority="none",
        profile=profile,
        status=decision(new["status"], delta["counts"], relation["status"]),
        tools=ids,
        before=old,
        after=new,
        contracts=relation,
        delta=delta,
    )


def brief(report, digest):
    delta = report["delta"]
    relation = report["contracts"]

    def end(item):
        if item is None:
            return None
        slot = [item["index"], item["status"]]
        if item["status"] != "proved":
            witness = (
                item.get("countermodel") if "countermodel" in item else item.get("args")
            )
            slot.append(item.get("reason"))
            if witness is not None:
                slot.append(witness)
        return slot

    findings = [
        [r["id"], r["breaks"], r["incomplete"]]
        for r in relation.get("rows", [])
        if r["breaks"] or r["incomplete"]
    ]
    result = dict(
        schema="semaprax.compact-edit-preview.v1",
        full=digest,
        profile=report["profile"],
        status=report["status"],
        proofs=[report[k]["status"] for k in ("before", "after")],
        contracts=relation["status"],
        counts={k: v for k, v in delta["counts"].items() if v or k == "lost"},
    )
    if findings:
        result["findings"] = findings
    if relation.get("incomplete"):
        result["incomplete"] = relation["incomplete"]
    if delta["changes"]:
        result["changes"] = [
            [
                r["kind"],
                r["owner"][1] if r["owner"][0] == "declaration" else r["owner"],
                r["phase"],
                end(r["before"]),
                end(r["after"]),
            ]
            for r in delta["changes"]
        ]
    return result


def render(report, compact, budget, prior):
    raw = review.encode(report)
    require(len(raw) <= review.MAX_REPORT, "full report too large")
    require(prior is None or raw == prior, "stale receipt")
    out = review.encode(brief(report, review.digest(raw))) if compact else raw
    require(len(out) <= budget <= review.MAX_REPORT, "response limit")
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--profile", choices=sorted(ENGINES), required=True)
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute private scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        report = generate(args.compiler, args.before, args.after, args.profile)
        wire = render(report, args.compact, args.max_bytes, prior)
        sys.stdout.buffer.write(wire)
        return EXIT[report["status"]]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Preview refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
