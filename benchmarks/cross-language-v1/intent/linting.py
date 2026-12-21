"""Replay matched standalone lint cases and a checked rename on trusted local tools."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import reruns as r  # noqa: E402

c = r.c
AUDIT = c.ROOT / "scripts/verification_audit/lint_delta.py"
HISTORY = {
    **r.HISTORY,
    "reruns.json": "82b15f0dff83492e4c3f1ebf0800be7722cba24143c060645fcddee3efb17ebd",
    "interactions.json": "4cdc834835c14912e1dd6e8984016763c7ba576a4e70126cd147b1c6a281c954",
}
INVALID = {
    "intent": b'module advice version "1.0.0";\nentry function main() returns Int { return missing; }\n',
    "spx": b'module advice;\n@id("app.main")\nfn main() -> i64 { missing }\n',
}
REPAIR = b"""module repair;
@id("app.main")
fn main() -> i64 {
    let _hint = 8;
    _hint + _hint
}
"""


def digest(path):
    c.require(path.is_absolute() and path.is_file(), "absolute file required")
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def drivers():
    files = [
        Path(__file__).resolve(),
        HERE / "study.py",
        HERE / "reruns.py",
        c.HERE / "corpus.py",
        AUDIT,
        HERE / "lint.spx",
        HERE / "lint.intent",
    ]
    return {p.relative_to(c.ROOT).as_posix(): digest(p) for p in files}


def pins(args):
    def git(*options):
        return subprocess.check_output(
            ["git", "-C", args.upstream, *options], timeout=15
        ).strip()

    c.require(
        args.upstream.is_absolute() and args.scratch.is_absolute(),
        "absolute paths required",
    )
    c.require(
        git("rev-parse", "HEAD").decode() == r.s.UPSTREAM
        and not git("status", "--porcelain"),
        "Intent checkout drift",
    )
    c.require(
        {name: digest(HERE / name) for name in HISTORY} == HISTORY,
        "prior archive drift",
    )
    return dict(
        upstream=r.s.UPSTREAM,
        history=HISTORY,
        binaries={
            "compiler": digest(args.compiler),
            "intentc": digest(args.intentc),
            "stage2": digest(args.stage2),
            "python": digest(Path(sys.executable)),
        },
        drivers=drivers(),
    )


def record(args, work, enc):
    rows = {}

    def call(name, cmd, status=0, env=None):
        with (
            tempfile.TemporaryFile(dir=work) as out,
            tempfile.TemporaryFile(dir=work) as err,
        ):
            proc = subprocess.run(
                cmd,
                cwd=work,
                stdin=subprocess.DEVNULL,
                stdout=out,
                env=env,
                stderr=err,
                timeout=125,
            )
            c.require(out.tell() + err.tell() <= 1 << 20, "unexpected output size")
            out.seek(0)
            err.seek(0)
            a, b = out.read(), err.read()
        c.require(
            proc.returncode == status, f"{name} returned {proc.returncode}: {b[:160]!r}"
        )
        c.require(os.fsencode(work) not in a + b, "scratch path in response")
        rows[name] = {
            "exit": status,
            "stdout": a.decode(),
            "stderr": b.decode(),
            "cost": c.measure(a + b, enc),
        }
        return a or b

    spx = args.compiler
    for ext, invalid in INVALID.items():
        (work / ("lint." + ext)).write_bytes((HERE / ("lint." + ext)).read_bytes())
        (work / ("invalid." + ext)).write_bytes(invalid)
    for op in ("lint", "check"):
        call("intent_" + op, [args.intentc, op, "lint.intent"])
        call("invalid_" + op, [args.intentc, op, "invalid.intent"], int(op == "check"))
    for key, filename in (
        ("intent_lint", "lint.intent"),
        ("invalid_lint", "invalid.intent"),
    ):
        call(
            key + "_stage2",
            [args.intentc, "lint", "--self-hosted", filename],
            env={**os.environ, "INTENT_STAGE2_LINT": str(args.stage2)},
        )
    path = work / "lint.spx"
    before = path.read_bytes()
    subprocess.run(
        [spx, "fmt", path.name],
        cwd=work,
        check=True,
        timeout=125,
        stdout=subprocess.DEVNULL,
    )
    c.require(path.read_bytes() == before, "noncanonical fixture")
    graph = json.loads(
        subprocess.check_output([spx, "graph", path.name], cwd=work, timeout=125)
    )
    lint = [spx, "check", path.name, "--lint"]
    call("default", lint)
    full = call("review", [*lint, "--review", "--json"])
    c.require(graph["revision"] == json.loads(full)["revision"], "graph drift")
    call("brief", [*lint, "--review", "--brief", "--json"])
    call("summary", [*lint, "--review", "--summary"])
    call("lines", [*lint, "--review", "--lines"])
    call(
        "invalid_review",
        [spx, "check", "invalid.spx", "--lint", "--review", "--json"],
        1,
    )
    repair = work / "repair.spx"
    repair.write_bytes(REPAIR)
    base = [spx, "check", repair.name, "--lint"]
    call("fix", [*base, "--fix-plan", "--json"])
    plan = json.loads(call("plan", [*base, "--rename-plan", "--json"]))
    preview = [*base, "--rename-preview", plan["source"]]
    candidate = call("preview", preview)
    c.require(repair.read_bytes() == REPAIR, "preview wrote source")
    shifted = b"// shifted\n" + REPAIR
    repair.write_bytes(shifted)
    call("stale", preview, 1)
    c.require(repair.read_bytes() == shifted, "stale write")
    collision = r.replace(REPAIR, b"let _hint", b"let hint = 9;\n    let _hint")
    repair.write_bytes(collision)
    call("collision", [*base, "--rename-plan", "--json"])
    c.require(repair.read_bytes() == collision, "collision write")
    repair.write_bytes(REPAIR)
    after = work / "next.spx"
    delta = [
        sys.executable,
        "-B",
        "-I",
        AUDIT,
        "--compiler",
        spx,
        "--scratch",
        work,
        "--before",
        repair,
        "--after",
        after,
        "--strict",
    ]
    for key, source, status in (
        ("fixed", candidate, 0),
        ("shifted", shifted, 0),
        ("regression", REPAIR.replace(b"_hint", b"_other"), 1),
        ("incomplete", REPAIR.replace(b'@id("app.main")\n', b""), 1),
    ):
        after.write_bytes(source)
        report = call(key, delta, status)
        receipt = work / "receipt.json"
        receipt.write_bytes(report)
        call(key + "_brief", [*delta, "--brief", "--verify", receipt], status)
        c.require(
            after.read_bytes() == source and repair.read_bytes() == REPAIR,
            "delta wrote source",
        )
    for ext, invalid in INVALID.items():
        c.require(
            (work / ("invalid." + ext)).read_bytes() == invalid
            and (work / ("lint." + ext)).read_bytes()
            == (HERE / ("lint." + ext)).read_bytes(),
            "lint source drift",
        )
    return rows


def validate(rows):
    for key in ("intent_lint", "invalid_lint"):
        c.require(rows[key] == rows[key + "_stage2"], "stage2 divergence")

    def doc(key):
        return json.loads(rows[key]["stdout"])

    c.require(
        "4 warning(s)" in rows["intent_lint"]["stdout"] + rows["intent_lint"]["stderr"]
        and "No errors" in rows["intent_check"]["stdout"],
        "Intent observations changed",
    )
    c.require(
        "No lint warnings" in rows["invalid_lint"]["stdout"]
        and "undeclared variable" in rows["invalid_check"]["stderr"]
        and "SPX-T202" in str(rows["invalid_review"]),
        "invalid control changed",
    )
    c.require(
        doc("review")["total"] == 7
        and doc("review")["complete"]
        and rows["summary"]["stdout"] == "7 lint 0 compiler 0 incomplete\n",
        "review drift",
    )
    c.require(
        doc("brief")["evidence"] == rows["review"]["cost"]["sha256"], "review binding"
    )
    c.require(
        doc("fix")["status"] == doc("collision")["status"] == "manual"
        and doc("plan")["status"] == "ready"
        and "stale_source" in rows["stale"]["stderr"],
        "unexpected repair status",
    )
    c.require(
        rows["preview"]["stdout"].encode() == REPAIR.replace(b"_hint", b"hint"),
        "wrong preview",
    )
    for key, counts in (
        ("fixed", (0, 1, 0)),
        ("shifted", (0, 0, 1)),
        ("regression", (1, 1, 0)),
        ("incomplete", None),
    ):
        full, brief = doc(key), doc(key + "_brief")
        c.require(
            brief["evidence"] == rows[key]["cost"]["sha256"]
            and brief["counts"] == full["counts"]
            and full["passed"] == brief["passed"] == (key in ("fixed", "shifted")),
            "delta drift",
        )
        if counts:
            c.require(
                tuple(full["counts"][k] for k in ("added", "removed", "retained"))
                == counts,
                "wrong delta",
            )
        else:
            c.require(not full["complete"], "expected incomplete")


def run(args):
    tools = pins(args)
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        rows = record(args, Path(dest), c.encoders())
    validate(rows)
    c.require(pins(args) == tools, "tool drift")
    return r.s.encode(dict(schema="semaprax.intent-linting.v1", tools=tools, rows=rows))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "intentc", "stage2", "upstream", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    options = parser.parse_args()
    output = run(options)
    if options.verify:
        c.require(output == c.read(options.verify, 1 << 20), "archive mismatch")
    sys.stdout.buffer.write(output)
