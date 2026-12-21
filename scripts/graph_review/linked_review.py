"""Check scalar and structured result or argument policies against fresh linked HIR."""

import argparse
import base64
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import linked_flow as flow  # noqa: E402
import linked_structures as structures  # noqa: E402
import review  # noqa: E402

require = flow.require
MAX_POLICY = 16384
MAX_QUESTIONS = 64
MAX_BATCH_WORK = 100_000


def pins(adapter):
    require(adapter.is_absolute() and adapter.is_file(), "expected absolute adapter")
    files = [
        Path(__file__),
        Path(flow.__file__),
        Path(structures.__file__),
        Path(structures.linked_scalar.__file__),
        Path(review.__file__),
        Path(__file__).with_name("linked_hir.rs"),
        Path(__file__).with_name("linked_shapes.rs"),
    ]
    return dict(
        adapter=review._file_digest(adapter),
        python=review._file_digest(Path(sys.executable)),
        files={p.name: review._file_digest(p) for p in files},
    )


def snapshot(adapter, subject, scratch, structured=False, *, interfaces=False):
    flags = ["--interfaces"] if interfaces else ["--structured"] if structured else []
    with tempfile.TemporaryFile(dir=scratch) as out:
        res = subprocess.run(
            [adapter, *flags, subject],
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=subprocess.DEVNULL,
            timeout=30,
            cwd=scratch,
        )
        require(res.returncode == 0, "compiler refused linked subject")
        out.seek(0)
        data = out.read(review.MAX_GRAPH + 1)
        require(0 < len(data) <= review.MAX_GRAPH, "projection size limit")
        return data


def checked(adapter, source, scratch, *, structured=False, interfaces=False):
    require(
        not interfaces or structured, "interface inventory requires structured review"
    )
    require(
        source.is_absolute() and scratch.is_absolute() and scratch.is_dir(),
        "expected absolute subject and scratch",
    )
    project = source.name == "semaprax.toml"
    require(project or source.suffix == ".spx", "expected semaprax.toml or .spx")
    tools = pins(adapter)
    raw = review.read(source, review.MAX_SOURCE)
    with tempfile.TemporaryDirectory(dir=scratch) as folder:
        work = Path(folder)
        subject = source
        if not project:
            subject = work / "input.spx"
            subject.write_bytes(raw)
        data = snapshot(adapter, subject, work, structured, interfaces=interfaces)
        doc = review.decode(data)
        require(
            doc["schema"]
            == ("semaprax.linked-hir.v2" if structured else "semaprax.linked-hir.v1"),
            "unexpected adapter schema",
        )
        require(project == (doc["project"] is not None), "wrong subject kind")
        if project:
            require(
                data
                == snapshot(adapter, subject, work, structured, interfaces=interfaces),
                "linked project drift",
            )
        else:
            require(raw == review.read(subject, review.MAX_SOURCE), "input copy drift")
    require(
        raw == review.read(source, review.MAX_SOURCE) and tools == pins(adapter),
        "input or tool drift",
    )
    header = dict(
        tools=tools, source=review.digest(raw), projection=review.digest(data)
    )
    if project:
        header.update(
            project_revision=doc["project"]["project_revision"],
            graph_digest=doc["project"]["graph_digest"],
        )
    return doc, header


def evaluate(checked_input, raw):
    doc, header = checked_input
    policy = review.decode(raw, MAX_POLICY)
    structured = doc["schema"] == structures.Analysis.schema
    version = "v2" if structured else "v1"
    analyzer = structures.Analysis if structured else flow.Analysis
    if (
        type(policy) is dict
        and policy.get("schema") == f"semaprax.linked-batch-policy.{version}"
    ):
        require(
            set(policy) == {"schema", "policies"}
            and type(policy["policies"]) is list
            and 0 < len(policy["policies"]) <= MAX_QUESTIONS,
            "invalid policy batch",
        )
        questions = []
        work = size = 0
        for question in policy["policies"]:
            analysis = analyzer(doc)
            row = dict(policy=question, **analysis.run(question))
            work += analysis.work + analysis.steps
            if structured:
                work += analysis.shape_work
            require(work <= MAX_BATCH_WORK, "aggregate work limit")
            size += len(review.encode(row))
            require(size <= review.MAX_REPORT, "aggregate size limit")
            questions.append(row)
        return dict(
            schema=f"semaprax.linked-batch.{version}",
            authority="none",
            **header,
            policy_digest=review.digest(raw),
            questions=questions,
            decision="deny"
            if any(q["decision"] == "deny" for q in questions)
            else "no_violation",
        )
    evidence = analyzer(doc).run(policy)
    return dict(
        schema=f"semaprax.linked-review.{version}",
        authority="none",
        **header,
        policy=policy,
        policy_digest=review.digest(raw),
        **evidence,
    )


def counts(row):
    # Keep every affected slot and mode, even if a single trace won't fit.
    groups = {}
    for finding in row["findings"]:
        key = (finding["source"], finding["mode"])
        groups[key] = groups.get(key, 0) + 1
    return [[i, m, n] for (i, m), n in sorted(groups.items())]


def render(report, limit=None, prior=None):
    full = review.encode(report)
    require(len(full) <= review.MAX_REPORT, "report size limit")
    if prior is not None:
        require(full == prior, "replay mismatch")
    if limit is None:
        return full
    require(
        type(limit) is int and 0 < limit <= review.MAX_REPORT, "invalid byte budget"
    )
    version = report["schema"].rsplit(".", 1)[-1]
    brief = dict(
        schema=f"semaprax.linked-brief.{version}",
        authority="none",
        sha256=base64.urlsafe_b64encode(hashlib.sha256(full).digest()).decode("ascii"),
        decision=report["decision"],
    )
    if "questions" in report:
        brief.update(
            schema=f"semaprax.linked-batch-brief.{version}",
            questions=[
                [q["decision"], q["boundaries"], counts(q)] for q in report["questions"]
            ],
        )
    else:
        brief.update(boundaries=report["boundaries"], counts=counts(report))
    data = review.encode(brief)
    require(len(data) <= limit, "budget cannot carry decision")
    return data


class Once(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest, None) is not None:
            parser.error(f"repeated {option_string}")
        setattr(namespace, self.dest, values)


def run(args):
    require(args.policy.is_absolute(), "expected absolute policy")
    raw = review.read(args.policy, MAX_POLICY)
    prior = None
    if args.verify:
        require(args.verify.is_absolute(), "expected absolute receipt")
        prior = review.read(args.verify, review.MAX_REPORT)
    policy = review.decode(raw, MAX_POLICY)
    require(type(policy) is dict, "invalid policy")
    structured = policy.get("schema") in (
        "semaprax.linked-policy.v2",
        "semaprax.linked-batch-policy.v2",
    )
    report = evaluate(
        checked(args.adapter, args.source, args.scratch, structured=structured), raw
    )
    require(raw == review.read(args.policy, MAX_POLICY), "policy drift")
    return render(report, args.max_bytes, prior), report["decision"] == "deny"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("adapter", "source", "policy", "scratch", "verify"):
        parser.add_argument(
            "--" + name, required=name != "verify", type=Path, action=Once
        )
    parser.add_argument("--max-bytes", type=int, action=Once)
    args = parser.parse_args(argv)
    try:
        data, denied = run(args)
    except (
        ValueError,
        OSError,
        subprocess.SubprocessError,
        KeyError,
        TypeError,
        RecursionError,
    ) as error:
        print(f"linked review refused: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(data)
    return int(denied)


if __name__ == "__main__":
    sys.exit(main())
