"""Replay Intent-generated tests, project summaries and local SEMAPRAX target observations."""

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
AUDIT = c.ROOT / "scripts/verification_audit"
ARCHIVE = "82b15f0dff83492e4c3f1ebf0800be7722cba24143c060645fcddee3efb17ebd"
MAIN = b'@id("probe.main")\nfn main() -> i64\n{\n    0\n}\n\n'


def pins(args):
    tools = r.pins(args)

    def digest(path):
        c.require(path.is_absolute() and path.is_file(), "absolute file required")
        with path.open("rb") as source:
            return hashlib.file_digest(source, "sha256").hexdigest()

    c.require(digest(HERE / "reruns.json") == ARCHIVE, "previous comparison drift")
    tools["history"] = {**r.HISTORY, "reruns.json": ARCHIVE}
    tools["binaries"]["clang"] = digest(args.clang)
    files = [
        Path(__file__).resolve(),
        HERE / "reruns.py",
        AUDIT / "pairs.py",
        AUDIT / "portable.py",
    ]
    files.extend(
        HERE / f"{base}.{ext}"
        for base in ("wide", "mixed")
        for ext in ("spx", "intent")
    )
    tools["drivers"].update(
        {f.relative_to(c.ROOT).as_posix(): digest(f) for f in files}
    )
    return tools


def programs(ext):
    mixed = (HERE / ("mixed." + ext)).read_bytes()
    wide = (HERE / ("wide." + ext)).read_bytes()
    # Keep one working mixed-type control independent of the emitted assertion's scope.
    constant = mixed
    for old, new in (
        (b"result == x", b"result == 0"),
        (b"x + 1", b"1"),
        (
            b"return x;" if ext == "intent" else b"else { x }",
            b"return 0;" if ext == "intent" else b"else { 0 }",
        ),
    ):
        constant = r.replace(constant, old, new)
    center = wide.replace(b"== 100", b"== 50")
    repaired = r.replace(wide, b"x + 1", b"x")
    yield "mixed", "mixed", mixed
    yield "mixed_fixed", "mixed", r.replace(mixed, b"x + 1", b"x")
    yield "constant", "mixed", constant
    yield (
        "constant_fixed",
        "mixed",
        r.replace(
            constant,
            b"return 1;" if ext == "intent" else b"{ 1 }",
            b"return 0;" if ext == "intent" else b"{ 0 }",
        ),
    )
    yield "wide", "wide", wide
    yield "center", "wide", center
    yield "wide_fixed", "wide", repaired


def generated(args, work, enc):
    env = {
        "PATH": os.pathsep.join([str(args.node.parent), "/usr/bin", "/bin"]),
        "LC_ALL": "C",
        "HOME": str(work),
        "TMPDIR": str(work),
    }
    rows = {}
    for name, base, src in programs("intent"):
        path = work / (base + ".intent")
        path.write_bytes(src)
        output = work / (base + "_test.intent")
        output.unlink(missing_ok=True)
        emit = r.invoke(
            work, [args.intentc, "test-gen", "--emit", path.name], 0, enc, env
        )
        raw = c.read(output, 65536)
        c.require(b'test "auto: edge contracts"' in raw, "missing test")
        cmd = [args.intentc, "test", "--target", "js", output.name]
        if name in ("mixed", "mixed_fixed"):
            # Only this diagnostic embeds the absolute temporary directory.
            p = subprocess.run(
                cmd,
                cwd=work,
                env=env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=30,
            )
            prefix = os.fsencode(work) + b"/"
            c.require(
                p.returncode == 1
                and not p.stdout
                and len(p.stderr) < 65536
                and p.stderr.count(prefix) == 1
                and b"undeclared variable 'x'" in p.stderr,
                "unexpected mixed diagnostic",
            )
            msg = p.stderr.replace(prefix, b"")
            test = dict(
                exit=1,
                stream="stderr",
                text=msg.decode(),
                normalized="removed scratch prefix",
                cost=c.measure(msg, enc),
            )
        else:
            test = r.invoke(work, cmd, int(name == "center"), enc, env)
            c.require(
                ("1 failed" if name == "center" else "1 passed") in test["text"],
                "unexpected test outcome",
            )
        c.require(
            src == path.read_bytes() and output.read_bytes() == raw,
            "generated source drift",
        )
        rows[name] = dict(
            source=c.digest(src),
            emit=emit,
            generated=raw.decode(),
            cost=c.measure(raw, enc),
            test=test,
        )
    return rows


def summaries(args, work, enc):
    (work / "semaprax.toml").write_bytes(r.MANIFEST)
    (work / "src").mkdir()
    (work / "src/app.spx").write_bytes(r.APP)
    path = work / "src/tests.spx"
    original = (HERE / "suite.spx").read_bytes()
    path.write_bytes(original)
    rows = {}

    def call(key, expected, code, *extra):
        row = r.invoke(
            work, [args.compiler, "test", ".", "--summary", *extra], code, enc
        )
        c.require(row["text"] == expected + "\n", "wrong summary")
        rows[key] = row | {"source": c.digest(path.read_bytes())}

    call("broken", "suite 7 passed 1 failed 0 skipped", 1)
    call("one", "selected 1 passed 0 failed", 0, "--case", "probe.four")
    call("failure", "selected 0 passed 1 failed", 1, "--case", "probe.nested")
    fixed = r.replace(original, b"\n    x\n}", b"\n    x + 1\n}")
    path.write_bytes(fixed)
    call("fixed", "suite 8 passed 0 failed 0 skipped", 0)
    path.write_bytes(r.replace(fixed, MAIN, MAIN.replace(b"    0", b"    19")))
    call("main", "suite 7 passed 1 failed 0 skipped", 1)
    return rows


def audit(args, work, enc, tool):
    path = work / "cases.spx"
    cases = {}

    def call(key, src, code, *extra, brief=False):
        path.write_bytes(src)
        cmd = [
            sys.executable,
            "-B",
            "-I",
            AUDIT / (tool + ".py"),
            "--source",
            path,
            "--compiler",
            args.compiler,
            "--scratch",
            work,
            "--strict",
            *extra,
        ]
        full = r.invoke(work, cmd, code, enc)
        report = json.loads(full["text"])
        c.require(report["source"] == c.digest(src), "audit input drift")
        cases[key] = full
        if tool == "portable" and key == "broken":
            prior = work / "prior.json"
            prior.write_bytes(full["text"].encode())
            summary = r.invoke(work, [*cmd, "--summary", "--verify", prior], code, enc)
            c.require(
                summary["text"]
                == "pass/fail/incomplete cases 6/1/0 interpreter 6/1/0 native 6/1/0 wasm 6/1/0\n",
                "portable summary drift",
            )
            cases[key + "_summary"] = summary
        if brief:
            prior = work / "prior.json"
            prior.write_bytes(full["text"].encode())
            short = r.invoke(work, [*cmd, "--brief", "--verify", prior], code, enc)
            r.pair(full, short)
            cases[key + "_brief"] = short
        return report

    if tool == "portable":
        src = r.replace((HERE / "suite.spx").read_bytes(), MAIN, b"")
        extra = ["--clang", args.clang, "--node", args.node]
        for key, source, code in (
            ("broken", src, 1),
            ("fixed", r.replace(src, b"\n    x\n}", b"\n    x + 1\n}"), 0),
        ):
            report = call(key, source, code, *extra)
            c.require(
                report["selected"] == sorted(r.IDS)
                and all(
                    t == dict(passed=7 - code, failed=code, incomplete=0)
                    for t in report["target_counts"].values()
                ),
                "missing target observation",
            )
        call("one", src, 0, *extra, "--case", "probe.good", brief=True)
    else:
        for name, base, src in programs("spx"):
            opts = ["--function", base + ".edge"]
            if name == "center":
                call(
                    "center",
                    src,
                    1,
                    *opts,
                    "--midpoints",
                    "--max-cases",
                    "25",
                    brief=True,
                )
                continue
            call(
                name, src, int(not name.endswith("_fixed")), *opts, brief=name == "wide"
            )
            if name == "wide_fixed":
                call("small", src, 1, *opts, "--max-cases", "4")
                guard = r.replace(
                    src, b"    ensures", b"    requires x <= y\n    ensures"
                )
                call("guard", guard, 1, *opts)
    return cases


def run(args):
    before = pins(args)
    enc = c.encoders()
    with (
        tempfile.TemporaryDirectory(dir=args.scratch) as dest,
        tempfile.TemporaryDirectory(dir=args.cargo_scratch) as cargo,
    ):

        def directory(name):
            path = Path(dest) / name
            path.mkdir()
            return path

        upstream = r.intent(args, directory("upstream"), Path(cargo), enc)
        previous = json.loads((HERE / "reruns.json").read_bytes())
        c.require(upstream == previous["intent"], "prior Intent observations changed")
        result = dict(
            schema="semaprax.intent-interactions.v1",
            tools=before,
            intent={
                k: upstream[k]
                for k in (
                    "js_quiet",
                    "js_one_quiet",
                    "js_nested_quiet",
                    "all",
                    "repaired",
                )
            },
            generated=generated(args, directory("gen"), enc),
            summaries=summaries(args, directory("project"), enc),
            pairs=audit(args, directory("pairs"), enc, "pairs"),
            portable=audit(args, directory("portable"), enc, "portable"),
        )
    c.require(before == pins(args), "tool drift")
    return r.s.encode(result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (
        "compiler",
        "intentc",
        "node",
        "cargo",
        "rustc",
        "clang",
        "upstream",
        "scratch",
        "cargo-scratch",
        "verify",
    ):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    options = parser.parse_args()
    output = run(options)
    c.require(len(output) <= 1 << 20, "archive too large")
    if options.verify:
        c.require(output == c.read(options.verify, 1 << 20), "archive mismatch")
    sys.stdout.buffer.write(output)
