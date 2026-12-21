"""Replay pinned local SDK behavior, diagnostic cost and three review workflows."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

import tiktoken

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SCRIPTS = ROOT / "scripts"
UPSTREAM = "4d7b14311bff60a00511b48781fe965795a8fd64"
RELEASE = "ailang-0.0.1-beta.58-osx-arm64"
SDK_SHA = "07e56df390f51263ee17dffa417c4d46a09aa4d10bba0be2b5e574bb37a47143"
ENCODINGS = ("o200k_base", "cl100k_base")
GOOD = 'module demo;\n@id("app.main") fn main() -> i64 { 0 }\n'
SOURCES = {
    "good": GOOD,
    "syntax": GOOD.replace("0 }", ""),
    "name": GOOD.replace("0 }", "missing + wrong }"),
    "warning": GOOD.replace("@id", "fn unused() -> i64 { 7 }\n@id"),
}
CASES = {
    "clean": ["good"] * 16,
    "repeated": ["good"] * 4 + ["name"] * 8 + ["syntax"] * 4,
    "scattered": ["syntax", "warning", "good", "name"] * 4,
}
AOS = {
    "good.aos": "Program { Let(name=n) { Lit(value=1) } }\n",
    "syntax.aos": "Program { Let(name=n) {\n",
    "second.aos": "Program { Let(name=m) {\n",
    "name.aos": "Program { Let { Lit(value=1) } }\n",
}
FILES = [
    "target_review/doctor.py",
    "target_review/triage.py",
    "check_edits/resident.py",
    "capability_inventory/adapter_review.py",
    "graph_review/review.py",
    "project_dependency_review/review.py",
    "project_dependency_review/handoff.py",
    "project_dependency_review/handoff_fixture.py",
    "project_dependency_review/subject_fixture.rs",
    "surface_audit/cli_compat.py",
]


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def encode(value):
    return json.dumps(
        value, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode()


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def pin(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def costs(raw, enc):
    return {
        "bytes": len(raw),
        **{key: len(codec.encode_ordinary(raw.decode())) for key, codec in enc.items()},
    }


def invoke(argv, work, status=0, data=b"", refused=False):
    env = {
        "LC_ALL": "C",
        "PATH": "/usr/bin:/bin",
        "HOME": str(work),
        "TMPDIR": str(work),
    }
    proc = subprocess.run(
        argv, cwd=work, input=data, capture_output=True, env=env, timeout=60
    )
    require(
        proc.returncode == status
        and bool(proc.stderr) == refused
        and len(proc.stdout) <= 4 << 20,
        (
            str(argv[0]),
            str(argv[1]),
            proc.returncode,
            proc.stdout[:120],
            proc.stderr[:200],
        ),
    )
    if refused:
        require(not proc.stdout, "partial refusal")
    return proc.stdout


def sdk(probe, work, enc):
    require(pin(probe.archive) == SDK_SHA, "unexpected SDK archive")
    # Verified archive only. Never fetch, install globally or accept an
    # executable path from any of the archived transcripts.
    with tarfile.open(probe.archive) as ar:
        require(all(m.isfile() or m.isdir() for m in ar), "unexpected entry")
        ar.extractall(work, filter="data")
    root = work / RELEASE
    run = work / "run"
    run.mkdir()
    for name, text in AOS.items():
        (run / name).write_text(text)
    commands = root / "libexec/ailang/commands"
    files = {p.stem: pin(p) for p in sorted(commands.glob("*.aibc1"))}
    manifest = tomllib.loads((probe.upstream / "manifests/commands.toml").read_text())
    launcher = [
        "/usr/bin/sandbox-exec",
        "-D",
        "SDK=" + str(root),
        "-D",
        "WORK=" + str(run),
        "-f",
        HERE / "sdk.sb",
    ]
    public = [*launcher, root / "bin/ailang"]
    private = [
        *launcher,
        root / "bin/aivm-runtime",
        "run",
        commands / "parse-check.aibc1",
        "--",
    ]
    probes = {}
    for key, cmd, args, exit_code in [
        ("version", public, ["--version"], 0),
        ("agents", public, ["agent", "list"], 0),
        ("doctor", public, ["doctor", ".", "--target", "nonexistent"], 2),
        ("publicParse", public, ["parse-check", "good.aos"], 2),
        ("clean", private, ["parse-check", "good.aos"], 0),
        ("name", private, ["parse-check", "name.aos"], 0),
        ("syntax", private, ["parse-check", "syntax.aos"], 1),
        ("multi", private, ["parse-check", "good.aos", "syntax.aos", "second.aos"], 1),
        ("reverse", private, ["parse-check", "second.aos", "syntax.aos"], 1),
        ("missing", private, ["parse-check", "absent.aos"], 1),
    ]:
        out = invoke([*cmd, *args], run, exit_code)
        probes[key] = dict(
            args=args,
            public=cmd is public,
            status=exit_code,
            out=out.decode(),
            cost=costs(out, enc),
        )
    require(all((run / n).read_text() == s for n, s in AOS.items()), "input drift")
    return dict(
        release=RELEASE,
        sha256=SDK_SHA,
        upstream=UPSTREAM,
        runtime=tomllib.loads((root / "sdk-runtime.toml").read_text())["runtime"],
        manifest=sorted(manifest["commands"]),
        payloads=files,
        probes=probes,
        inputs={k: costs(v.encode(), enc) for k, v in AOS.items()},
    )


def routes(compiler, work, enc):
    out = {}
    for name, sequence in CASES.items():
        inputs = [SOURCES[k] for k in sequence]
        raw = encode(inputs)
        code = int(name != "clean")
        replies = {}
        for mode in ("batch", "verdict", "triage"):
            value = invoke([compiler, "check", "--" + mode + "-json"], work, code, raw)
            replies[mode] = dict(cost=costs(value, enc), wire=value.decode())
        # Follow up on one original error with its complete brief messages.
        if code:
            index = sequence.index("name")
            buf = inputs[index].encode()
            value = invoke([compiler, "check", "--brief-json"], work, 1, buf)
            replies["focus"] = dict(
                index=index,
                request=costs(buf, enc),
                cost=costs(value, enc),
                wire=value.decode(),
            )
        out[name] = dict(request=costs(raw, enc), exit=code, replies=replies)
    return out


def reviews(args, work, enc):
    compiler = args.compiler
    rows = {}

    def tool(path, *options, status=0, data=b"", refused=False):
        return invoke(
            [sys.executable, "-I", "-S", "-B", SCRIPTS / path, *options],
            work,
            status,
            data,
            refused,
        )

    def record(key, value):
        rows[key] = dict(wire=value.decode(), cost=costs(value, enc))

    setup = ["--compiler", compiler, "--scratch", work]
    for profile, flags in [
        ("missing", []),
        ("unavailable", ["--profile", "fixture-v1"]),
    ]:
        raw = invoke([compiler, "doctor", *flags, "--target", "all", "--json"], work, 1)
        record(profile, raw)
        record(
            profile + "Lines",
            tool("target_review/doctor.py", "--lines", status=1, data=raw),
        )
    for k, v in SOURCES.items():
        (work / (k + ".spx")).write_text(v)
    paths = [work / (k + ".spx") for k in CASES["repeated"]]
    record("list", tool("target_review/triage.py", *setup, *paths, status=1))
    record(
        "detail",
        tool("target_review/triage.py", *setup, "--focus", "6", *paths, status=1),
    )
    record(
        "compatibility",
        tool("surface_audit/cli_compat.py", *setup, "--expect-version", "0.11.0"),
    )
    src = ROOT / "examples/lifecycle.spx"
    changed = work / "changed.spx"
    changed.write_text(
        src.read_text().replace("platform.token.release", "platform.token.audit")
    )
    adapter = "capability_inventory/adapter_review.py"
    base = work / "baseline.json"
    base.write_bytes(tool(adapter, *setup, "--source", src))
    record("adapterBaseline", base.read_bytes())
    for k, extra in [("adapter", []), ("adapterCompact", ["--compact"])]:
        record(
            k,
            tool(
                adapter,
                *setup,
                "--source",
                changed,
                "--baseline",
                base,
                *extra,
                status=1,
            ),
        )
    sys.path.insert(0, str(SCRIPTS / "project_dependency_review"))
    import handoff_fixture as fx

    root = work / "original"
    fx.make_diamond(root, compiler, args.helper)
    frozen = work / "handoff.json"
    handoff = "project_dependency_review/handoff.py"
    frozen.write_bytes(tool(handoff, *setup, "--project", root, "--full"))
    record("handoff", frozen.read_bytes())
    copy = work / "relocated"
    shutil.copytree(root, copy)
    record("relocated", tool(handoff, *setup, "--project", copy, "--verify", frozen))
    # A real, independently checked replacement of the same version.
    replacement = work / "replacement"
    fx.make_diamond(replacement, compiler, args.helper, leaf=2)
    require(
        frozen.read_bytes()
        != tool(handoff, *setup, "--project", replacement, "--full"),
        "stale handoff",
    )
    tool(
        handoff,
        *setup,
        "--project",
        replacement,
        "--verify",
        frozen,
        status=1,
        refused=True,
    )
    rows["sameVersionRefused"] = True
    return rows


def pins(args):
    def git(*cmd):
        return subprocess.check_output(["git", "-C", args.upstream, *cmd]).strip()

    require(
        git("rev-parse", "HEAD").decode() == UPSTREAM
        and not git("status", "--porcelain"),
        "upstream drift",
    )
    files = [
        HERE / "study.py",
        HERE / "sdk.sb",
        ROOT / "examples/lifecycle.spx",
        *(SCRIPTS / name for name in FILES),
    ]
    return dict(
        compiler=pin(args.compiler),
        helper=pin(args.helper),
        python=pin(Path(sys.executable)),
        drivers={str(p.relative_to(ROOT)): pin(p) for p in files},
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("archive", "compiler", "scratch", "helper", "upstream", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    require(
        all(p is None or p.is_absolute() for p in vars(args).values()),
        "absolute paths required",
    )
    before = pins(args)
    enc = {name: tiktoken.get_encoding(name) for name in ENCODINGS}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        result = dict(
            schema="semaprax.ailangcore-study.v1",
            tools=before,
            sdk=sdk(args, work, enc),
            batches=routes(args.compiler, work, enc),
            reviews=reviews(args, work, enc),
        )
    require(before == pins(args) and pin(args.archive) == SDK_SHA, "tool drift")
    raw = encode(result) + b"\n"
    if args.verify:
        require(raw == args.verify.read_bytes(), "observation drift")
    sys.stdout.buffer.write(raw)


if __name__ == "__main__":
    main()
