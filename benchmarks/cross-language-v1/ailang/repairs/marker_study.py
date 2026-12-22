"""Recheck whole-line comment repairs against AILANG 1.2 on private copies."""

import argparse
import hashlib
import json
from pathlib import Path
import sys
import tempfile

import tiktoken

HERE = Path(__file__).resolve().parent
CLIENT = HERE.parents[3] / "scripts/check_edits"
sys.path.insert(0, str(HERE))
import compare as prior  # noqa: E402

sys.path.insert(0, str(CLIENT))
import markers as local  # noqa: E402

m, r = prior.m, local.r
require = r.require
AILANG_SHA = "69e52462743ebd117a0b888f3b543dc7c8519d1d8c7fcaee40f29cb8c4314992"
PROFILE = HERE.parent / "integers/run.sb"
CASES = (1, 12, 128, 129, 1024, 4096, 4097, 16384)


def pin(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def pins(args):
    require(pin(args.ailang) == AILANG_SHA, "release drift")
    return dict(
        ailang=AILANG_SHA,
        compiler=pin(args.compiler),
        tokenizer=tiktoken.__version__,
        drivers={
            str(p.relative_to(HERE.parents[3])): pin(p)
            for p in (
                Path(__file__).resolve(),
                HERE / "compare.py",
                Path(m.__file__),
                PROFILE,
                CLIENT / "markers.py",
                CLIENT / "resident.py",
            )
        },
    )


def costs(enc, raw):
    return dict(
        bytes=len(raw),
        sha256=pin_bytes(raw),
        **{k: len(e.encode_ordinary(raw.decode())) for k, e in enc.items()},
    )


def pin_bytes(data):
    return hashlib.sha256(data).hexdigest()


def ail_case(args, work, env, enc, source, n, blocked):
    file = work / "repair.ail"
    file.write_bytes(source)
    base = [
        "/usr/bin/sandbox-exec",
        "-D",
        f"BINARY={args.ailang}",
        "-D",
        f"WORK={work}",
        "-f",
        PROFILE,
        args.ailang,
        "check",
        "--json",
    ]

    def call(fix):
        code, out, err = m.invoke(
            base + (["--fix"] if fix else []) + [file.name], work, env
        )
        doc = m.decode(out)
        require(
            not err
            and code in (0, 1)
            and doc["file"] == file.name
            and doc["passed"] is (code == 0)
            and doc["error_count"] == len(doc["errors"])
            and bool(doc["errors"]) == (code == 1),
            "check status",
        )
        return out, [d["code"] for d in doc["errors"]]

    before, issues = call(False)
    require(
        file.read_bytes() == source and issues[0] == "PAR_HASH_COMMENT",
        "unexpected input",
    )
    fixed, remaining = call(True)
    saved = file.read_bytes()
    rechecked, current = call(False)
    require(
        file.read_bytes() == saved
        and saved == source.replace(b"# note ", b"-- note ")
        and saved.count(b"-- note ") == n,
        "unexpected rewrite",
    )
    require(
        remaining == current and bool(current) == blocked and fixed == rechecked,
        "post-fix drift",
    )
    return dict(
        input=costs(enc, source),
        initial=costs(enc, before),
        fixed=costs(enc, fixed),
        rechecked=costs(enc, rechecked),
        rewritten=n,
        residual=remaining,
        candidate=r.digest(saved),
    )


def spx_case(args, work, enc, source, n, blocked):
    def call(buf, op, *tail):
        status, raw = r.invoke(
            [args.compiler, "editor-buffer", op, *tail], buf, work, r.MAX_OUTPUT
        )
        require(status == 0, "compiler refusal")
        return raw, local.envelope(raw, buf, op)

    before, diagnostics = call(source, "check")
    require(
        diagnostics["status"] == "rejected"
        and diagnostics["diagnostics"][0]["code"] == "SPX-P001",
        "missing rejection",
    )
    raw, plan = call(source, "suggest-markers", str(local.MAX_PLAN))
    outcome = "unsupported" if blocked else "checked"
    require(plan["outcome"] == outcome, "wrong repair outcome")
    result = dict(
        input=costs(enc, source),
        initial=costs(enc, before),
        plan=costs(enc, raw),
        outcome=outcome,
    )
    if n <= 129:
        ordinary, report = call(source, "suggest", "65536")
        prior_outcome = outcome if n <= 128 else "limit"
        require(report["outcome"] == prior_outcome, "general repair drift")
        if prior_outcome == "checked":
            require(
                prior.rebuild(source, report)
                == source.replace(b"# note ", b"// note "),
                "general drift",
            )
        result.update(general=costs(enc, ordinary), generalOutcome=prior_outcome)
    if outcome != "checked":
        require(
            plan == dict(status="rejected", outcome=outcome, runs=[]), "partial output"
        )
        return result
    expected = source.replace(b"# note ", b"// note ")
    require(
        local.expand(source, plan) == expected and plan["count"] == n, "wrong expansion"
    )
    preview, view = call(
        source, "preview-markers", r.digest(source), r.digest(expected)
    )
    require(view["source"].encode() == expected, "wrong replay")
    status, candidate = local.verify(args.compiler, work, source)
    require(
        status == dict(checked=n, warnings=0) and candidate == expected, "local check"
    )
    return dict(
        **result,
        runs=plan["runs"],
        candidate=r.digest(expected),
        preview=costs(enc, preview),
        summary=costs(enc, r.encode(status)),
    )


def study(args):
    tools = pins(args)
    require(tools["tokenizer"] == "0.12.0", "tokenizer")
    enc = {k: tiktoken.get_encoding(k) for k in ("o200k_base", "cl100k_base")}
    cases = {}
    for n, blocked in [*((n, False) for n in CASES), (2, True)]:
        ail, spx = prior.files(n, blocked)
        with tempfile.TemporaryDirectory(dir=args.scratch) as root:
            work = Path(root)
            env = dict(
                PATH="/usr/bin:/bin",
                HOME=root,
                TMPDIR=root,
                AILANG_HOME=root,
                LC_ALL="C",
                GOMAXPROCS="1",
                GOMEMLIMIT="384MiB",
            )
            first = ail_case(args, work, env, enc, ail, n, blocked)
            second = spx_case(args, work, enc, spx, n, blocked)
            cases["blocked" if blocked else str(n)] = dict(
                ailang=first, semaprax=second
            )
    require(tools == pins(args), "input drift")
    return dict(schema="semaprax.ailang-markers.v1", tools=tools, cases=cases)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for k in ("compiler", "ailang", "scratch", "verify"):
        parser.add_argument("--" + k, type=Path, required=k != "verify")
    args = parser.parse_args()
    require(
        all(v is None or v.is_absolute() for v in vars(args).values()),
        "absolute paths required",
    )
    report = (
        json.dumps(study(args), sort_keys=True, separators=(",", ":")).encode() + b"\n"
    )
    if args.verify:
        require(args.verify.read_bytes() == report, "capture drift")
    sys.stdout.buffer.write(report)
