"""Run a paired test selection, failure and contract coverage study on trusted tools."""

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
import study as s  # noqa: E402

c = s.c
SUITE = HERE.parents[2] / "scripts/verification_audit/suite.py"
MANIFEST = b"""schema = "semaprax.project.v1"
name = "probe"
entry = "probe.app"
sources = ["src/app.spx", "src/tests.spx"]
web_exports = ["probe.identity"]
tests = ["probe.tests"]
"""
APP = b"""module probe.app;

@id("probe.app.main")
fn main() -> i64
{
    0
}

@id("probe.identity")
fn identity(x: i64) -> i64
{
    x
}
"""
IDS = (
    "probe.good",
    "probe.good_again",
    "probe.nested",
    "probe.four",
    "probe.five",
    "probe.six",
    "probe.seven",
)
GROUPS = ("1234", "125", "346", "5", "6", "7", "12")
ROOTS = [f"check.{k}" for k in "abcdefg"]
HISTORY = {
    "intent.json": "35a59f914155787903234e4c3e1c42a09b068adff683d4c38a2cf8921d9c102f",
    "targets.json": "c00164b0e4a63dbe07e3690e71dcfe6e65df83b2677a4cf2b0055327ba6542b6",
}


def replace(src, old, new):
    c.require(src.count(old) == 1, "fixture drift")
    return src.replace(old, new)


def coverage_source(bad=False):
    lines = ["module checks;"]
    for i in range(1, 8):
        lines.append(
            f'@id("checks.p{i}")\nfn p{i}() -> i64\n    ensures result == {i}\n{{\n    {i}\n}}'
        )
    for root, group in zip(ROOTS, GROUPS, strict=True):
        expr = " + ".join(f"p{n}()" for n in group)
        expected = sum(map(int, group)) + int(bad and root == "check.f")
        lines.append(
            f'@id("{root}")\nfn test_{root[-1]}() -> i64\n    ensures result == 0\n{{\n    if {expr} == {expected} {{ 0 }} else {{ 1 }}\n}}'
        )
    lines.append('@id("app.main")\nfn main() -> i64\n{\n    0\n}\n')
    return "\n\n".join(lines).encode()


def invoke(work, cmd, code, enc, env=None):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            cmd,
            cwd=work,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            timeout=125,
        )
        c.require(max(out.tell(), err.tell()) <= 1 << 20, "unexpected output size")
        out.seek(0)
        err.seek(0)
        raw, detail = out.read(), err.read()
    if proc.returncode != code or (raw and detail) or (detail and code == 0):
        raise ValueError(
            f"{cmd[1:]} returned {proc.returncode}, expected {code}: {detail[:300]!r} {raw[:160]!r}"
        )
    response = raw or detail
    c.require(os.fsencode(work) not in response, "leaked work path")
    return dict(
        exit=code,
        stream="stderr" if detail else "stdout",
        text=response.decode(),
        cost=c.measure(response, enc),
    )


def intent(args, work, external, enc):
    path = work / "cases.intent"
    source = (HERE / "suite.intent").read_bytes()
    path.write_bytes(source)
    env = {
        "PATH": os.pathsep.join(
            map(str, [args.node.parent, args.cargo.parent, "/usr/bin", "/bin"])
        ),
        "LC_ALL": "C",
        "HOME": str(work),
        "TMPDIR": str(external),
        "CARGO_HOME": str(work / "cargo-home"),
        "CARGO_TARGET_DIR": str(work / "cargo-target"),
        "CARGO_NET_OFFLINE": "true",
        "CARGO_BUILD_JOBS": "1",
        "RUST_TEST_THREADS": "1",
        "RUSTC": str(args.rustc),
    }
    rows = {}

    def call(key, opts, exit_code=0):
        result = invoke(
            work, [args.intentc, "test", *opts.split(), path.name], exit_code, enc, env
        )
        rows[key] = result | {"source": c.digest(path.read_bytes())}
        return result["text"]

    c.require(
        call("list", "--list").splitlines() == list(IDS), "Intent declarations changed"
    )
    c.require(
        call("list_none", "--list --filter absent") == "", "unexpected list match"
    )
    call("missing", "--target js --filter absent", 1)
    call("js", "--target js", 1)
    call("js_quiet", "--target js --quiet", 1)
    call("js_one", "--target js --filter probe.four")
    call("js_one_quiet", "--target js --filter probe.four --quiet")
    call("js_nested", "--target js --filter probe.nested", 1)
    call("js_nested_quiet", "--target js --filter probe.nested --quiet", 1)
    call("js_prefix", "--target js --filter probe.good")
    call("wasm", "--target wasm --quiet")
    call("all", "--all-targets", 1)
    path.write_bytes(
        replace(
            source,
            b'test "probe.nested"',
            b'@target_specific("rust")\ntest "probe.nested"',
        )
    )
    call("js_omitted", "--target js --filter probe.nested")
    call("annotated", "--all-targets", 1)
    # A marker in the excluded body is observable only if the runner invokes it.
    path.write_bytes(
        replace(
            source,
            b"assert_eq(apply",
            b'print("EXCLUDED_CASE_WAS_RUN"); assert_eq(apply',
        )
    )
    marker = call("js_control", "--target js --filter probe.four", 1)
    c.require(
        "output: EXCLUDED_CASE_WAS_RUN\n" in marker, "excluded-body signal missing"
    )
    path.write_bytes(replace(source, b"return x;", b"return x + 1;"))
    call("repaired", "--all-targets")
    return rows


def pair(full, compact):
    report = json.loads(full["text"])
    verdict = json.loads(compact["text"])
    c.require(
        full["exit"] == compact["exit"]
        and verdict["evidence"] == full["cost"]["sha256"],
        "inconsistent evidence",
    )
    return report, verdict


def semaprax(args, work, enc):
    (work / "src").mkdir()
    (work / "src/app.spx").write_bytes(APP)
    (work / "semaprax.toml").write_bytes(MANIFEST)
    path = work / "src/tests.spx"
    source = (HERE / "suite.spx").read_bytes()
    path.write_bytes(source)
    results = {}

    def call(key, cmd, code=0):
        result = invoke(work, [args.compiler, *cmd], code, enc)
        results[key] = result | {"source": c.digest(path.read_bytes())}
        return results[key]

    def test(key, opts, code=0):
        return call(key, ["test", ".", "--json", *opts], code)

    def paired(key, opts, code=0):
        full, brief = pair(
            test(key, opts, code), test(key + "_brief", [*opts, "--brief"], code)
        )
        c.require(
            [r["stable_id"] for r in full["cases"]] == brief["cases"]
            and full["project_revision"] == brief["project_revision"]
            and full["passed"] == brief["passed"]
            and full["suite_executed"] is brief["suite_executed"] is False,
            "selection drift",
        )
        return full

    listing = paired("list", ["--list"])
    c.require(
        sorted(IDS) == [r["stable_id"] for r in listing["cases"]],
        "wrong case inventory",
    )
    lines = call("list_lines", ["test", ".", "--list", "--lines"])
    c.require(
        lines["text"] == "".join(x + "\n" for x in sorted(IDS)), "line listing mismatch"
    )
    revision = ["--if-revision", listing["project_revision"]]
    test("whole", [], 1)
    for name in ("four", "good", "nested"):
        lines = call(
            name + "_lines",
            ["test", ".", "--case", "probe." + name, "--lines", *revision],
            int(name == "nested"),
        )
        expected = (
            "FAIL probe.nested ensures\n"
            if name == "nested"
            else f"PASS probe.{name}\n"
        )
        c.require(lines["text"] == expected, "line status mismatch")
        one = paired(
            name, ["--case", "probe." + name, *revision], int(name == "nested")
        )
        c.require(
            one["selected"] == 1 and one["cases"][0]["stable_id"] == "probe." + name,
            "widened selection",
        )
    test("missing", ["--case", "absent", *revision], 1)
    ordered = ["--case", "probe.good", "--case", "probe.four"]
    both = test("two", [*ordered, *revision])
    c.require(
        both == test("reversed", [*ordered[2:], *ordered[:2], *revision]), "order drift"
    )
    location = [
        "interpret",
        "src/tests.spx",
        "--function",
        "probe.apply",
        "--arg",
        "40",
        "--failure-site",
    ]
    fault = call("site", location, 1)
    (work / "failed.json").write_bytes(fault["text"].encode())
    replay = [*location, "--verify", "failed.json"]
    c.require(call("verified", replay, 1) == fault, "replay mismatch")
    path.write_bytes(replace(source, b"\n    0\n}", b"\n    19\n}"))
    test("main_failed", [], 1)
    test("isolated", ["--case", "probe.four"])
    path.write_bytes(replace(source, b"\n    x\n}", b"\n    x + 1\n}"))
    test("stale", ["--case", "probe.nested", *revision], 1)
    call("stale_site", replay, 1)
    call("repaired_site", location)
    test("repaired", [])
    return results


def coverage(args, work, enc):
    path = work / "cover.spx"
    roots = work / "roots.json"
    roots.write_bytes(s.encode(ROOTS))
    prior = work / "coverage.json"
    rows = {}

    def invoke_suite(name, code, *extra):
        cmd = [
            sys.executable,
            "-I",
            "-B",
            SUITE,
            "--compiler",
            args.compiler,
            "--source",
            path,
            "--scratch",
            work,
            "--roots",
            roots,
            "--strict",
            *extra,
        ]
        rows[name] = invoke(work, cmd, code, enc)
        return rows[name]

    path.write_bytes(coverage_source())
    full = invoke_suite("full", 0)
    prior.write_bytes(full["text"].encode())
    report, _ = pair(full, invoke_suite("brief", 0, "--brief", "--verify", prior))
    c.require(
        report["minimum_roots"] == ["check.b", "check.c", "check.f"], "unexpected cover"
    )
    invoke_suite("twice", 3, "--min-roots", "2")
    path.write_bytes(coverage_source(True))
    invoke_suite("failed", 3)
    return rows


def pins(args):
    def file(path):
        c.require(path.is_absolute() and path.is_file(), "absolute file required")
        with path.open("rb") as f:
            return hashlib.file_digest(f, "sha256").hexdigest()

    for name in ("cargo", "rustc", "node"):
        path = getattr(args, name)
        c.require(
            path.name == name and os.pathsep not in str(path.parent),
            "invalid tool path",
        )
    c.require(
        args.upstream.is_absolute()
        and args.scratch.is_absolute()
        and args.cargo_scratch.is_absolute(),
        "absolute paths required",
    )

    def git(*args_):
        return subprocess.check_output(
            ["git", "-C", args.upstream, *args_], timeout=15
        ).strip()

    c.require(
        git("rev-parse", "HEAD").decode() == s.UPSTREAM
        and not git("status", "--porcelain"),
        "Intent checkout drift",
    )
    c.require(
        {name: file(HERE / name) for name in HISTORY} == HISTORY,
        "previous archive drift",
    )
    files = [
        Path(__file__).resolve(),
        SUITE,
        HERE / "suite.intent",
        HERE / "suite.spx",
        HERE / "study.py",
        c.HERE / "corpus.py",
    ]
    return dict(
        upstream=s.UPSTREAM,
        history=HISTORY,
        binaries={
            k: file(getattr(args, k))
            for k in ("compiler", "intentc", "node", "cargo", "rustc")
        },
        drivers={p.relative_to(c.ROOT).as_posix(): file(p) for p in files},
    )


def run(args):
    before = pins(args)
    enc = c.encoders()
    with (
        tempfile.TemporaryDirectory(dir=args.scratch) as dest,
        tempfile.TemporaryDirectory(dir=args.cargo_scratch) as temp,
    ):
        work = Path(dest)
        projects = {}
        for name in ("intent", "project", "coverage"):
            projects[name] = work / name
            projects[name].mkdir()
        upstream = intent(args, projects["intent"], Path(temp), enc)
        project = semaprax(args, projects["project"], enc)
        suite = coverage(args, projects["coverage"], enc)
    c.require(before == pins(args), "tool drift")
    return s.encode(
        dict(
            schema="semaprax.intent-reruns.v1",
            tools=before,
            intent=upstream,
            project=project,
            coverage=suite,
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (
        "compiler",
        "intentc",
        "node",
        "cargo",
        "rustc",
        "upstream",
        "scratch",
        "cargo-scratch",
        "verify",
    ):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    options = parser.parse_args()
    output = run(options)
    if options.verify:
        c.require(output == c.read(options.verify, 1 << 20), "archive mismatch")
    sys.stdout.buffer.write(output)
