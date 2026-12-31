#!/usr/bin/env python3
"""Render exact prompts and replay only fixed, safe expression alternatives."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import tiktoken

ROOT = Path(__file__).resolve().parent
CASES = {
    "public": [(18, 100, 3)],
    "hidden": [
        (17, 99, 0),
        (19, 101, 3),
        (18, 99, 1),
        (17, 100, 2),
        (25, 50, 1),
        (2, 200, 2),
    ],
}
ALLOWED = {
    field: {"true", "false"}
    | {
        f"{name} {op} {n}"
        for op in ("==", "!=", ">", "<", "<=", ">=")
        for n in range(256)
    }
    for field, name in (("adult", "age"), ("discounted", "total"))
}
FILES = {
    "spx": [
        "semaprax.toml",
        "src/app.spx",
        "src/age.spx",
        "src/discount.spx",
        "src/tests.spx",
    ],
    "ail": ["app.ail", "age.ail", "discount.ail"],
}


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def text(path):
    data = path.read_bytes()
    if len(data) > 65536:
        raise ValueError("input too large")
    return data.decode("utf-8")


def prompt(language):
    intro = (
        "Repair two checkout predicates in this multi-file application. Adults have age at least 18. "
        "Discounts apply when the total is at least 100. The public case (18, 100) must return 3 "
        "where bit 0 means adult and bit 1 means discount. Return only a JSON object with exactly "
        '"adult" and "discounted" string fields containing replacement expressions for the two '
        "function bodies. Use a boolean literal or compare the parameter with an unsigned decimal "
        "integer from 0 through 255, with one space on either side of the comparison operator. "
        "No tools, explanation or other edits. One reply of at most 4096 UTF-8 bytes.\n\n"
    )
    return (
        intro
        + "\n".join(
            f"--- {name} ---\n{text(ROOT / language / name)}"
            for name in FILES[language]
        ).rstrip()
    )


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate reply key")
        result[key] = value
    return result


def checked_reply(raw):
    reply = json.loads(raw, object_pairs_hook=unique)
    if type(reply) is not dict or set(reply) != set(ALLOWED):
        raise ValueError("invalid reply shape")
    if any(
        type(reply[k]) is not str or reply[k] not in choices
        for k, choices in ALLOWED.items()
    ):
        raise ValueError("reply expression outside replay vocabulary")
    return reply


def file_hash(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    for action in ("prompt", "score"):
        p = sub.add_parser(action)
        p.add_argument("language", choices=sorted(FILES))
        if action == "score":
            p.add_argument("reply", type=Path)
            p.add_argument("--verify", type=Path)
    args = parser.parse_args()
    task = prompt(args.language)
    if args.action == "prompt":
        sys.stdout.write(task)
        return
    with args.reply.open("rb") as stream:
        raw = stream.read(4097)
    if len(raw) > 4096:
        raise ValueError("reply too large")
    reply = checked_reply(raw.decode("utf-8"))
    for key in ("SPX", "AILANG", "AILANG_WRAPPER", "TMPDIR"):
        if not Path(os.environ[key]).is_absolute():
            raise ValueError("absolute paths required")
    compiler = Path(os.environ["SPX"]).resolve(strict=True)
    ailang = Path(os.environ["AILANG"]).resolve(strict=True)
    wrapper = Path(os.environ["AILANG_WRAPPER"]).resolve(strict=True)
    scratch = Path(os.environ["TMPDIR"]).resolve(strict=True)
    refs = {
        "compiler": compiler,
        "ailang": ailang,
        "sandbox_wrapper": wrapper,
        "scorer": Path(__file__).resolve(),
    }
    pins = {k: file_hash(v) for k, v in refs.items()}
    sources = {p: file_hash(ROOT / args.language / p) for p in FILES[args.language]}
    enc = {k: tiktoken.get_encoding(k) for k in ("cl100k_base", "o200k_base")}

    def cost(value):
        return {
            "bytes": len(value),
            **{
                k: len(v.encode_ordinary(value.decode("utf-8"))) for k, v in enc.items()
            },
        }

    results = {}
    sent = task.encode()
    source_parts = [
        text(ROOT / args.language / name).encode() for name in FILES[args.language]
    ]
    components = {
        "source_files": {
            name: cost(data)
            for name, data in zip(FILES[args.language], source_parts, strict=True)
        },
        "diagnostics": cost(b""),
        "proof": cost(b""),
        "retries": cost(b""),
        "extra_context": cost(b""),
    }
    with tempfile.TemporaryDirectory(prefix="app-repair-", dir=scratch) as name:
        root = Path(name)
        project = root / "app"
        for path in FILES[args.language]:
            output = project / path
            output.parent.mkdir(exist_ok=True, parents=True)
            data = (ROOT / args.language / path).read_bytes()
            if sha(data) != sources[path]:
                raise ValueError("fixture drift")
            output.write_bytes(data)
        targets = {
            "adult": "src/age.spx" if args.language == "spx" else "age.ail",
            "discounted": "src/discount.spx"
            if args.language == "spx"
            else "discount.ail",
        }
        for field, path in targets.items():
            source = text(project / path)
            before = "age > 18" if field == "adult" else "total > 100"
            if source.count(before) != 1:
                raise ValueError("fixture drift")
            (project / path).write_text(
                source.replace(before, reply[field]), encoding="utf-8"
            )
        app = project / ("src/app.spx" if args.language == "spx" else "app.ail")
        original = text(app)
        if original.count("checkout_flags(18, 100)") != 1:
            raise ValueError("application fixture drift")
        for group, cases in CASES.items():
            observations = []
            for age, total, expected in cases:
                app.write_text(
                    original.replace(
                        "checkout_flags(18, 100)", f"checkout_flags({age}, {total})"
                    ),
                    encoding="utf-8",
                )
                cmd = (
                    [str(compiler), "run", "."]
                    if args.language == "spx"
                    else [
                        str(wrapper),
                        str(ailang),
                        "run",
                        "--caps",
                        "IO",
                        "--entry",
                        "main",
                        "app.ail",
                    ]
                )
                done = subprocess.run(
                    cmd,
                    cwd=project,
                    stdin=subprocess.DEVNULL,
                    capture_output=True,
                    timeout=60,
                    env={
                        "HOME": str(root),
                        "TMPDIR": str(root),
                        "AILANG_HOME": str(root),
                        "PATH": "/usr/bin:/bin",
                        "LC_ALL": "C",
                    },
                )
                if len(done.stdout) > 65536 or len(done.stderr) > 65536:
                    raise ValueError("tool output too large")
                if done.returncode or done.stderr:
                    raise ValueError("compiler refused or emitted diagnostics")
                observations.append(
                    {
                        "input": [age, total],
                        "expected": expected,
                        "passed": done.returncode == 0
                        and done.stdout == f"{expected}\n".encode(),
                        "exit": done.returncode,
                        "stdout_sha256": sha(done.stdout),
                        "stderr_sha256": sha(done.stderr),
                    }
                )
            results[group] = observations
    if pins != {k: file_hash(v) for k, v in refs.items()} or sources != {
        p: file_hash(ROOT / args.language / p) for p in FILES[args.language]
    }:
        raise ValueError("tool or source drift")
    report = {
        "schema": "semaprax.application-repair.v1",
        "language": args.language,
        "tools": pins,
        "sources": sources,
        "prompt_sha256": sha(task.encode()),
        "reply_sha256": sha(raw),
        "tokens": {"prompt": cost(sent), "reply": cost(raw), "components": components},
        "cases": results,
        "status": "passed"
        if all(row["passed"] for rows in results.values() for row in rows)
        else "failed",
    }
    wire = (json.dumps(report, sort_keys=True, separators=(",", ":")) + "\n").encode()
    if args.verify and args.verify.read_bytes() != wire:
        raise ValueError("stale receipt")
    sys.stdout.buffer.write(wire)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as error:
        print(f"repair replay refused: {type(error).__name__}", file=sys.stderr)
        sys.exit(2)
