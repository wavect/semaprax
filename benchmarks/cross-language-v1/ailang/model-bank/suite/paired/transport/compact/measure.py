"""Replay both file banks offline. Count answer transport, excluding prompts."""

import argparse
from importlib.metadata import version
import json
from pathlib import Path
import subprocess
import sys
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import packet  # noqa: E402

codec, p = packet.codec, packet.prepare
c = p.c
METRICS = ("bytes", "cl100k_base", "o200k_base")
LANES = ("spx", "packet", "ailang")


TRIAL_SHA256 = "cc6540fef0775da3231c4855aac688c36cc0df0f6ee3cc0e56848971347ede2c"


def check_rows(rows, saved, engines):
    c.require([r["model"] for r in rows] == c.suite.MODELS, "model pairing")
    stages = dict(public="passed", hidden="passed", extra="passed")
    for row, evidence in zip(rows, saved, strict=True):
        c.require(
            row["status"] == "answered" and row["model"] == evidence["model"],
            "missing or unpaired answer",
        )
        for task, source in p.decode(row["answer"].encode(), False).items():
            record = evidence["tasks"][task]["raw"]
            c.require(
                record["sha256"] == c.digest(source.encode())
                and record["passed"] is True
                and record["phases"] == {engine: stages for engine in engines},
                f"{row['model']} {task}: unverified file",
            )


def verified_banks(read):
    trial = read(p.HERE / "results.json")
    c.require(c.digest(trial) == TRIAL_SHA256, "original trial drift")
    saved = json.loads(trial, object_pairs_hook=c.base.unique)

    def original(name):
        data = read(p.HERE / name)
        c.require(c.digest(data) == saved["files"][name], f"{name}: trial input drift")
        return data

    original("collection.json")
    banks = {}
    for language, engines in (
        ("spx", ("project",)),
        ("ailang", ("evaluator", "strict_vm")),
    ):
        stem = "file-" + language
        rows = c.base.bank_rows(original(stem + ".json"), original(stem + ".txt"))
        check_rows(rows, saved["batches"][stem]["rows"], engines)
        banks[language] = rows
    return banks


def load(compiler):
    files = {}

    def read(path):
        data = c.read(path)
        files[path.relative_to(c.base.SUITE).as_posix()] = c.digest(data)
        return data

    for source in (
        Path(__file__).resolve(),
        HERE / "packet.py",
        HERE / "codec.py",
        p.HERE / "prepare.py",
        c.HERE / "compare.py",
    ):
        read(source)
    banks = verified_banks(read)
    return dict(
        suite=c.suite.pins(compiler), files=files, tiktoken=version("tiktoken")
    ), banks


def controls(compiler, scratch, raw):
    """Drive the CLI including a failing fourth project. Every refusal must be atomic."""
    out = {}

    def refuse(label, data, message):
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                packet.__file__,
                "unpack",
                "--compiler",
                compiler,
                "--scratch",
                scratch,
            ],
            input=data,
            capture_output=True,
            timeout=180,
        )
        c.require(
            result.returncode == 2
            and result.stdout == b""
            and result.stderr == f"packet refused: {message}\n".encode(),
            f"unexpected refusal for {label}: {result.stderr[:200]!r}",
        )
        out[label] = dict(
            input_sha256=c.digest(data), error=message, exit=2, stdout_bytes=0
        )

    tag, module, files = json.loads(raw)
    refuse(
        "incomplete",
        codec.wire([tag, module, {k: v for k, v in files.items() if k != "compose"}]),
        "expected four named tasks",
    )
    refuse("version", codec.wire(["?", module, files]), "unknown packet version")
    refuse("oversize", raw.ljust(codec.MAX_BYTES + 1), "invalid packet size")
    helper, candidate = files["compose"]
    files["compose"] = [candidate]
    refuse(
        "missing_helper", codec.wire([tag, module, files]), "compose: invalid candidate"
    )
    files["compose"] = [helper, [*candidate[:3], "0"]]
    refuse(
        "wrong_last",
        codec.wire([tag, module, files]),
        "compose: public checks wrong_result",
    )
    return out


def report(compiler, scratch):
    import tiktoken.load

    c.base.inventory()
    inputs, banks = load(compiler)
    with patch.object(
        tiktoken.load, "read_file", side_effect=ValueError("missing tokenizer cache")
    ):
        encoders = {key: tiktoken.get_encoding(key) for key in METRICS[1:]}

    def count(raw):
        return dict(
            sha256=c.digest(raw),
            bytes=len(raw),
            **{
                key: len(enc.encode_ordinary(raw.decode()))
                for key, enc in encoders.items()
            },
        )

    rows = []
    for spx, ail in zip(banks["spx"], banks["ailang"], strict=True):
        original, peer = spx["answer"].encode(), ail["answer"].encode()
        files = p.decode(original, False)
        raw = codec.pack(files)
        c.require(codec.wire(codec.unpack(raw)) == original, "answer drift")
        bundle = json.loads(packet.checked(compiler, scratch, raw, "prepare"))
        c.require(
            bundle["input_sha256"] == c.digest(original)
            and bundle["compiler_sha256"] == inputs["suite"]["base"]["compiler"],
            "unbound bundle",
        )
        tasks = {}
        for task, source in files.items():
            checked = bundle["files"][task]
            digest = c.digest(source.encode())
            c.require(checked == dict(source=source, sha256=digest), "file drift")
            phases = c.spx_stage(compiler, scratch, task, checked["source"])
            c.require(
                phases == dict(public="passed", hidden="passed", extra="passed"),
                f"{task}: {phases}",
            )
            tasks[task] = dict(sha256=digest, phases=phases)
        if not rows:
            refusals = controls(compiler, scratch, raw)
        sizes = dict(spx=count(original), packet=count(raw), ailang=count(peer))
        c.require(
            all(
                sizes["packet"][k] < sizes[other][k]
                for k in METRICS
                for other in ("spx", "ailang")
            ),
            "size regression",
        )
        rows.append(
            dict(model=spx["model"], sizes=sizes, tasks=tasks, answer_byte_exact=True)
        )
    totals = {
        lane: {k: sum(r["sizes"][lane][k] for r in rows) for k in METRICS}
        for lane in LANES
    }
    c.require(load(compiler)[0] == inputs, "input drift")
    return dict(
        schema="semaprax.compact-files.v1",
        profile=codec.VERSION,
        inputs=inputs,
        rows=rows,
        totals=totals,
        refusals=refusals,
        model_calls=0,
        ailang_execution=False,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            c.suite.render(report(args.compiler, args.scratch), args.verify)
        )
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        print(f"measurement refused: {exc}", file=sys.stderr)
        raise SystemExit(2)
