"""Replay paired one-turn SEMAPRAX file and packet answers without repairs."""

import argparse
import json
from importlib.metadata import version
from unittest.mock import patch
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import packet  # noqa: E402

p, codec = packet.prepare, packet.codec
c = p.c
ORDER = [
    "haiku/file",
    "haiku/ailang",
    "haiku/packet",
    "sonnet/packet",
    "sonnet/ailang",
    "sonnet/file",
]
PRIOR_ORDER = [pair for pair in ORDER if not pair.endswith("/ailang")]
AILANG = "a43f8a21ea3ae8c5f57171bc65877a8851f65408fa46f5780308ea87630422ee"
ALIASES = ["haiku", "sonnet"]
# The fresh sonnet alias differs from the earlier, independently pinned bank.
MODELS = ["claude-haiku-5-5", "claude-sonnet-5-6"]
INPUTS = ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens")
ORIGINAL = "93019efc48936b91b8908055c130c0fbf00eebb835176b97fdacf3b5c43a91d1"


PACKET = "36a6c3bb874c9a844b94ceec34cee8db5da40875f96a1f764b771c5559911241"
SYSTEM = "Complete the supplied programming task. Follow the specified output format exactly."


def check_prior(attempts):
    c.require(
        type(attempts) is list and len(attempts) == len(PRIOR_ORDER), "missing attempts"
    )
    for pair, row in zip(PRIOR_ORDER, attempts, strict=True):
        expected = dict(
            pair=pair,
            cli="Claude Code 2.1.354",
            status="unavailable",
            reason="subscription_limit",
            is_error=True,
            resolved_model=None,
            prompt_sha256=ORIGINAL if pair.endswith("/file") else PACKET,
            answer=None,
            usage=dict.fromkeys((*INPUTS, "output_tokens"), 0),
        )
        c.require(
            row == expected
            and row["is_error"] is True
            and all(type(v) is int for v in row["usage"].values()),
            "invalid excluded attempt",
        )


def check_usage(row, usage):
    if row["status"] == "unavailable":
        c.require(usage is None, "usage without response")
        return
    c.require(
        type(usage) is dict
        and usage.keys() == {*INPUTS, "output_tokens"}
        and all(type(v) is int and v >= 0 for v in usage.values())
        and row["input_tokens"] == sum(usage[k] for k in INPUTS)
        and row["output_tokens"] == usage["output_tokens"],
        "usage mismatch",
    )


def load(compiler):
    files = {}

    def read(path):
        data = c.read(path)
        files[path.relative_to(c.base.SUITE).as_posix()] = c.digest(data)
        return data

    for module in (sys.modules[__name__], packet, codec, p, c):
        read(Path(module.__file__).resolve())
    read(HERE / "extract.py")
    meta = json.loads(read(HERE / "collection.json"), object_pairs_hook=c.base.unique)
    c.require(
        type(meta) is dict
        and meta.get("batch_order") == ORDER
        and meta.get("order") == list(p.TASKS)
        and meta.get("requested_models") == ALIASES
        and meta.get("access") == "existing subscription"
        and meta.get("date") == "2026-12-21"
        and meta.get("system_prompt") == SYSTEM
        and meta.get("cli") == "Claude Code 2.1.354"
        and meta.get("output_includes_thinking") is True
        and meta.get("input_token_components")
        == ["input", "cache_creation", "cache_read"]
        and meta.get("tools") == []
        and type(meta.get("max_turns")) is int
        and meta["max_turns"] == 1
        and type(meta.get("usage")) is dict
        and meta["usage"].keys() == set(ORDER),
        "collection mismatch",
    )
    check_prior(meta.get("prior_attempts"))
    prompts = {k: read(HERE / f"{k}.txt") for k in ("file", "packet", "ailang")}
    c.require(
        prompts["ailang"] == read(p.HERE / "file-ailang.txt")
        and c.digest(prompts["ailang"]) == AILANG,
        "AILANG prompt drift",
    )
    original = read(p.HERE / "file-spx.txt")
    c.require(
        prompts["file"] == original and c.digest(original) == ORIGINAL,
        "file prompt drift",
    )
    _, _, template, tasks = original.split(b"\n", 3)
    _, _, compact, problems = prompts["packet"].split(b"\n", 3)
    c.require(
        c.digest(prompts["packet"]) == PACKET
        and tasks == problems
        and codec.pack(p.decode(template, False)) == compact,
        "packet prompt drift",
    )

    banks = {}
    for mode, prompt in prompts.items():
        rows = c.base.bank_rows(read(HERE / f"{mode}.json"), prompt)
        c.require([r["model"] for r in rows] == MODELS, "model pairing")
        for alias, row in zip(ALIASES, rows, strict=True):
            c.require(row["transport"] == "claude-cli", "transport mismatch")
            check_usage(row, meta["usage"][f"{alias}/{mode}"])
        banks[mode] = rows
    return dict(suite=c.suite.pins(compiler), files=files), banks


def cli(mode, raw, compiler, scratch):
    """Submit original bytes once to the same entry points that users run."""
    command = [packet.__file__, "prepare"] if mode == "packet" else [p.__file__]
    result = subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            *command,
            "--compiler",
            compiler,
            "--scratch",
            scratch,
        ],
        input=raw,
        capture_output=True,
        timeout=180,
    )
    if result.returncode == 2:
        prefix = b"packet refused: " if mode == "packet" else b"bundle refused: "
        c.require(
            not result.stdout and result.stderr.startswith(prefix),
            "partial output or unexpected refusal",
        )
        return None
    c.require(result.returncode == 0 and not result.stderr, "CLI failure")
    return json.loads(result.stdout, object_pairs_hook=c.base.unique)


def score(mode, row, compiler, scratch, identity):
    # A missing answer and a malformed envelope both consume their four slots.
    raw = row["answer"].encode() if row["answer"] is not None else None
    files, bundle = {}, None
    if raw is not None:
        bundle = cli(mode, raw, compiler, scratch)
        try:
            expanded = codec.wire(codec.unpack(raw)) if mode == "packet" else raw
            files = p.decode(expanded, False)
        except ValueError:
            c.require(bundle is None, "accepted undecodable answer")
        if mode == "packet" and files:
            c.require(
                codec.unpack(codec.pack(files)) == files, "packet round-trip drift"
            )

    tasks = {}
    for task in p.TASKS:
        text = files.get(task)
        phases = c.spx_stage(compiler, scratch, task, text)
        tasks[task] = dict(
            sha256=c.digest(text.encode()) if text else None,
            phases=phases,
            passed=c.verdict(phases),
        )

    public = all(t["phases"]["public"] == "passed" for t in tasks.values())
    c.require((bundle is not None) == public, "public CLI and project checks disagree")
    if public:
        c.require(
            bundle
            == dict(
                schema="semaprax.validation-bundle.v1",
                mode="raw",
                compiler_sha256=identity,
                input_sha256=c.digest(expanded),
                files={
                    k: dict(source=v, sha256=tasks[k]["sha256"])
                    for k, v in files.items()
                },
            ),
            "bundle drift",
        )
    return dict(
        **c.record(row),
        answer_sha256=c.digest(raw) if raw is not None else None,
        valid_map=bool(files),
        public_bundle=public,
        accepted=public and all(t["passed"] for t in tasks.values()),
        tasks=tasks,
    )


def score_ail(row, ailang, scratch):
    raw = row["answer"].encode() if row["answer"] is not None else None
    try:
        files = p.decode(raw or b"", False)
    except ValueError:
        files = {}
    tasks = {}
    for task in p.TASKS:
        text = files.get(task)
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            phases = c.ail_stage(ailang, Path(root), task, text)
        c.require(phases.keys() == c.MODES.keys(), "missing AILANG mode")
        tasks[task] = dict(
            sha256=c.digest(text.encode()) if text else None,
            phases=phases,
            passed=c.outcome(phases),
        )
    public = all(
        mode["public"] == "passed"
        for task in tasks.values()
        for mode in task["phases"].values()
    )
    return dict(
        **c.record(row),
        answer_sha256=c.digest(raw) if raw is not None else None,
        valid_map=bool(files),
        public_bundle=public,
        accepted=all(task["passed"] for task in tasks.values()),
        tasks=tasks,
    )


def summary(rows):
    costs = c.costs(rows)
    usage = (costs["input_tokens"], costs["output_tokens"])
    costs["total_tokens"] = sum(usage) if None not in usage else None
    return dict(
        rows=rows,
        total_cost=costs,
        answered=sum(r["status"] == "answered" for r in rows),
        unavailable=sum(r["status"] == "unavailable" for r in rows),
        known_tokens=sum(
            (r["input_tokens"] or 0) + (r["output_tokens"] or 0) for r in rows
        ),
        projects=len(rows) * len(p.TASKS),
        passed=sum(t["passed"] for row in rows for t in row["tasks"].values()),
        public_bundles=sum(row["public_bundle"] for row in rows),
        accepted=sum(row["accepted"] for row in rows),
    )


def controls(compiler, ailang, scratch):
    checks = {}
    for task in p.TASKS:
        for label, expr in zip(
            ("reference", "mutant"), c.suite.TASKS[task][-2:], strict=True
        ):
            text = p.source(compiler, scratch, task, expr, "expressions")
            c.require(text, f"{task} {label} failed to format")
            actual = c.spx_stage(compiler, scratch, task, text)
            expected = "passed" if label == "reference" else "wrong_result"
            c.require(
                actual == dict(public="passed", hidden=expected, extra=expected),
                f"{task} {label} control failed",
            )
            checks[f"{task}-{label}"] = dict(
                sha256=c.digest(text.encode()), phases=actual
            )
        for label, expr in zip(
            ("reference", "mutant"), c.AIL_CONTROLS[task], strict=True
        ):
            with tempfile.TemporaryDirectory(dir=scratch) as root:
                text = c.ail_format(
                    ailang, Path(root), task, c.header(task) + "\n  " + expr + "\n"
                )
            c.require(text, f"{task} AILANG {label} failed to format")
            with tempfile.TemporaryDirectory(dir=scratch) as root:
                actual = c.ail_stage(ailang, Path(root), task, text)
            expected = "passed" if label == "reference" else "wrong_result"
            c.require(
                actual
                == {
                    key: dict(public="passed", hidden=expected, extra=expected)
                    for key in c.MODES
                },
                f"{task} AILANG {label} control failed",
            )
            checks[f"{task}-ailang-{label}"] = dict(
                sha256=c.digest(text.encode()), phases=actual
            )
    return checks


def transfers(banks):
    """Count original answer text, including whitespace, with no network fallback."""
    import tiktoken.load

    names = ("cl100k_base", "o200k_base")
    with patch.object(
        tiktoken.load, "read_file", side_effect=ValueError("missing tokenizer cache")
    ):
        encoders = {name: tiktoken.get_encoding(name) for name in names}
    return {
        mode: [
            dict(
                model=row["model"],
                **{
                    name: len(enc.encode_ordinary(row["answer"]))
                    if row["answer"] is not None
                    else None
                    for name, enc in encoders.items()
                },
            )
            for row in rows
        ]
        for mode, rows in banks.items()
    }


def report(compiler, ailang, scratch):
    c.require(
        compiler.is_absolute()
        and compiler.is_file()
        and ailang.is_absolute()
        and ailang.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    c.base.inventory()
    inputs, banks = load(compiler)
    identity = inputs["suite"]["base"]["compiler"]
    pinned = c.pins(compiler, ailang)
    verified = controls(compiler, ailang, scratch)
    batches = {
        mode: summary(
            [
                score_ail(row, ailang, scratch)
                if mode == "ailang"
                else score(mode, row, compiler, scratch, identity)
                for row in rows
            ]
        )
        for mode, rows in banks.items()
    }
    c.require(
        load(compiler) == (inputs, banks) and pinned == c.pins(compiler, ailang),
        "replay input drift",
    )
    return dict(
        schema="semaprax.direct-packet-trial.v1",
        inputs=inputs,
        paired=pinned,
        tiktoken=version("tiktoken"),
        transfer=transfers(banks),
        controls=verified,
        batches=batches,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--ailang", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            c.suite.render(
                report(args.compiler, args.ailang, args.scratch), args.verify
            )
        )
    except (ValueError, OSError, subprocess.TimeoutExpired) as exc:
        print(f"comparison refused: {exc}", file=sys.stderr)
        raise SystemExit(2)
