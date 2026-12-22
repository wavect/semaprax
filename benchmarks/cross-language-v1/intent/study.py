"""Replay a contract repair with the pinned Intent and SEMAPRAX compilers."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "thera")]
import corpus as c  # noqa: E402


UPSTREAM = "c8933f0a461db854597328f609464dac695ef7d1"
CASES = ("faulty", "repaired", "empty", "exclude", "intersect")
ID = "steps.step"


def inputs(case):
    c.require(case in CASES, "unknown fixture")
    a, b = [(HERE / ("step." + ext)).read_text() for ext in ("intent", "spx")]
    if case != "faulty":
        a = a.replace("return x;", "return x + 1;")
        b = b.replace("\n    x\n", "\n    x + 1\n")
    tail = {
        "empty": "x <= 40000",
        "exclude": "x <= 40003\n    requires x != 40002",
        "intersect": "x <= 40003\n    requires x >= 39998\n    requires x <= 40005",
    }.get(case, "x <= 40003")
    return [s.replace("x <= 40003", tail).encode() for s in (a, b)]


def run_cmd(work, argv, code=0, data=b"", path="/usr/bin:/bin", stderr=False):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            argv,
            cwd=work,
            input=data,
            stdout=out,
            stderr=err,
            env={"PATH": path, "LC_ALL": "C", "HOME": str(work), "TMPDIR": str(work)},
            timeout=30,
        )
        c.require(max(out.tell(), err.tell()) <= 1 << 20, "unexpected output size")
        out.seek(0)
        err.seek(0)
        raw, detail = out.read(), err.read()
        if proc.returncode != code or (detail and not stderr):
            raise ValueError(
                f"{argv[1:]} returned {proc.returncode}, expected {code}: {detail[:180]!r} {raw[:160]!r}"
            )
        return detail if stderr else raw


def intent(args, work, case, enc):
    def cmd(*opts, code=0):
        return run_cmd(
            work,
            [args.intentc, *opts, "step.intent"],
            code,
            path=str(args.z3.parent) + ":/usr/bin:/bin",
        )

    cmd("check")
    verify_exit = 0 if case == "empty" else 1
    report = cmd("verify", code=verify_exit)
    generated = cmd("test-gen")
    loop = re.search(rb"let mutable x: Int = (\d+);\s*while x <= (\d+) \{", generated)
    c.require(
        loop and generated.index(b"continue;") < generated.index(b"x = x + 1;"),
        "generator shape",
    )
    # Inspect the loop only. A rejected input can revisit the same guard.
    c.require(
        b"step.ensures" in report and b"Intent Verification Report" in report,
        "missing verification",
    )
    aggregate = re.findall(
        rb"^  step\.(requires|ensures)\s+(VERIFIED|UNVERIFIED)$", report, re.M
    )
    c.require(len(aggregate) == 2, "aggregate references")
    js = work / "step.js"
    js.unlink(missing_ok=True)
    cmd("build", "--target", "js")
    c.require(js.is_file() and not js.is_symlink(), "missing JavaScript output")
    outcome = (
        "returned"
        if case in ("repaired", "intersect")
        else "postcondition"
        if case == "faulty"
        else "precondition"
    )
    execution_exit = int(outcome != "returned")
    raw = run_cmd(work, [args.node, js], execution_exit, stderr=bool(execution_exit))
    if outcome == "returned":
        c.require(raw == b"40003\n", "wrong Intent result")
    else:
        c.require(
            ("Error: " + outcome.capitalize() + " failed:").encode() in raw,
            "unrelated JavaScript failure",
        )
    return dict(
        verify_exit=verify_exit,
        execution_exit=execution_exit,
        verify=c.measure(report, enc),
        test_gen=c.measure(generated, enc),
        bounds=list(map(int, loop.groups())),
        aggregate={k.decode(): v.decode() for k, v in aggregate},
        verified=report.count(b"VERIFIED: ") - report.count(b"UNVERIFIED: "),
        unverified=report.count(b"UNVERIFIED: "),
        js=c.digest(js.read_bytes()),
        execution=outcome,
    )


def spx(args, work, case, enc):
    def cmd(*opts, code=0, stderr=False):
        return run_cmd(work, [args.compiler, *opts], code, stderr=stderr)

    ordinary = json.loads(cmd("properties", "step.spx"))["functions"][0]
    c.require(ordinary["stable_id"] == ID, "wrong property")
    options = ["properties", "step.spx", "--guided", ID, "--strict"]
    status = {"faulty": 3, "empty": 4}.get(case, 0)
    raw = cmd(*options, code=status)
    receipt = json.loads(raw)
    compact = cmd(*options, "--brief", code=status)
    verdict = json.loads(compact)
    evidence = verdict["evidence"]
    c.require(
        evidence == c.digest(raw)
        and cmd(*options, "--expand", evidence, code=status) == raw,
        "wrong expansion",
    )
    c.require(
        verdict["outcome"]
        == {"faulty": "counterexample", "empty": "empty_domain"}.get(case, "complete"),
        "brief outcome",
    )
    c.require(len(compact) < len(raw), "brief grew")

    if case == "repaired":
        old = c.digest((work / "prior.json").read_bytes())
        c.require(
            b"evidence mismatch" in cmd(*options, "--expand", old, code=1, stderr=True),
            "stale expansion",
        )

        c.require(
            b"receipt mismatch"
            in cmd(*options, "--verify", "prior.json", code=1, stderr=True),
            "stale receipt",
        )
    (work / "prior.json").write_bytes(raw)
    c.require(
        cmd(*options, "--verify", "prior.json", code=status) == raw, "receipt mismatch"
    )
    expected = 0 if case in ("repaired", "intersect") else 1
    result = json.loads(
        cmd("interpret", "step.spx", "--function", ID, "--arg", "40002", code=expected)
    )["payload"]["outcome"]
    if expected:
        c.require(
            result["kind"] == "failed" and result["status"]["class"] == "contract",
            "wrong failure",
        )
        c.require(
            result["status"]["code"] == (2 if case == "faulty" else 1), "wrong phase"
        )
    else:
        c.require(
            result["kind"] == "returned" and result["value"] == "40003",
            "wrong SEMAPRAX result",
        )
    return dict(
        default_cases=ordinary["cases_attempted"],
        default_filtered=ordinary["filtered_cases"],
        guided=c.measure(raw, enc),
        brief=c.measure(compact, enc),
        verdict=verdict,
        strict_exit=status,
        receipt=receipt,
        execution_exit=expected,
        execution=result,
    )


def goals(args, work):
    # The fixture has the same four contract expressions as the repaired standalone example.
    module = inputs("repaired")[1].split(b'@id("steps.main")')[0].rstrip() + b"\n"
    (work / "steps.spx").write_bytes(module)
    (work / "app.spx").write_text(
        'module app;\nuse function @id("steps.step") from steps as step;\n\n@id("app.main")\nfn main() -> i64\n{\n    step(40002)\n}\n'
    )
    (work / "checks.spx").write_text(
        'module checks;\nuse function @id("steps.step") from steps as step;\n\n@id("checks.main")\nfn main() -> i64\n{\n    if step(40002) == 40003 { 0 } else { 1 }\n}\n'
    )
    (work / "semaprax.toml").write_text(
        'schema = "semaprax.project.v1"\nname = "steps"\nentry = "app"\nsources = ["app.spx", "checks.spx", "steps.spx"]\nweb_exports = ["steps.step"]\ntests = ["checks"]\n'
    )
    base = [args.compiler, "project-assurance-manifest", "semaprax.toml"]
    catalog = json.loads(run_cmd(work, [*base, "--goal-catalog", "--json"]))
    links = [r["selector"] for r in catalog["contracts"]]
    c.require(len(links) == 4, "goal inventory")

    def review(rows, code):
        request = dict(
            schema="semaprax.project-goals.v1",
            project_revision=catalog["project_revision"],
            goals=[dict(id="step.one", title="Advance by one", verified_by=rows)],
        )
        data = json.loads(
            run_cmd(
                work, [*base, "--goals", "--strict", "--json"], code, encode(request)
            )
        )
        goal = data["goals"][0]
        return dict(
            passed=data["strict_passed"],
            satisfaction=goal["satisfaction"],
            statuses=[r["status"] for r in goal["criteria"]],
            unlinked=len(data["coverage"]["unlinked"]),
        )

    result = dict(
        selectors=links,
        revision=catalog["project_revision"],
        full=review(links, 0),
        partial=review(links[:-1], 1),
        strong=review([dict(r, minimum_class="compiler_proved") for r in links], 1),
    )
    (work / "steps.spx").write_bytes(module.replace(b"x + 1\n}", b"x\n}"))
    result["stale"] = review(links, 1)
    return result


def encode(data):
    return (
        json.dumps(data, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
        + "\n"
    ).encode()


def observations(args):
    enc = c.encoders()
    rows = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        for case in CASES:
            a, b = inputs(case)
            (work / "step.intent").write_bytes(a)
            (work / "step.spx").write_bytes(b)
            rows[case] = dict(
                sources={"intent": c.measure(a, enc), "spx": c.measure(b, enc)},
                intent=intent(args, work, case, enc),
                spx=spx(args, work, case, enc),
            )
            c.require(
                (work / "step.intent").read_bytes() == a
                and (work / "step.spx").read_bytes() == b,
                "source drift",
            )
        return {"cases": rows, "goals": goals(args, work)}


def pins(args):
    def file(path):
        c.require(
            path.is_absolute() and path.is_file(),
            "trusted absolute tool paths required",
        )
        with path.open("rb") as f:
            return "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()

    def git(*args_):
        return (
            subprocess.check_output(["git", "-C", args.upstream, *args_], timeout=10)
            .decode()
            .strip()
        )

    c.require(
        git("rev-parse", "HEAD") == UPSTREAM and not git("status", "--porcelain"),
        "Intent checkout drift",
    )
    c.require(
        args.z3.name == "z3" and args.scratch.is_absolute() and args.scratch.is_dir(),
        "tool paths",
    )
    return dict(
        upstream=UPSTREAM,
        compiler=file(args.compiler),
        intentc=file(args.intentc),
        node=file(args.node),
        z3=file(args.z3),
        drivers={
            name: file(HERE / name)
            for name in ("history.py", "study.py", "step.spx", "step.intent")
        },
    )


def compare(args):
    import history

    before = pins(args)
    results = observations(args)
    old = history.replay(args)
    c.require(
        before == pins(args) and old["tools"]["compiler"] == before["compiler"],
        "tool drift",
    )
    return dict(schema="semaprax.intent-study.v1", tools=before, history=old, **results)


def options():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (
        "compiler",
        "intentc",
        "node",
        "z3",
        "upstream",
        "thera",
        "frontend",
        "scratch",
        "verify",
    ):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    return parser.parse_args()


if __name__ == "__main__":
    args = options()
    result = encode(compare(args))
    if args.verify:
        c.require(result == c.read(args.verify, 1 << 20), "archive mismatch")
    sys.stdout.buffer.write(result)
