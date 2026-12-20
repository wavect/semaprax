"""Measure exact shipped prompts and fresh SEMAPRAX teaching contexts."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "benchmarks/cross-language-v1/kodo"))
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import file_sha, require, sha  # noqa: E402

sys.path.insert(0, str(ROOT / "scripts/guide_examples"))
import context  # noqa: E402
import search  # noqa: E402

SECTION = "Habits from other languages: diagnostic examples"
ERROR = "SPX-P220"
MAX_OUTPUT = 4 * 1024 * 1024


def invoke(argv, work, env):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        result = subprocess.run(
            [str(x) for x in argv],
            cwd=work,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            timeout=60,
        )
        require(
            out.tell() <= MAX_OUTPUT and err.tell() <= 65536,
            "tool output exceeds limit",
        )
        out.seek(0)
        err.seek(0)
        return result.returncode, out.read(), err.read()


def output(argv, work, env):
    status, stdout, stderr = invoke(argv, work, env)
    require(status == 0 and not stderr and bool(stdout), "teaching output refused")
    return stdout


def header(raw):
    # Header is a recorded observation, not an asserted prompt version.
    return b"\n".join(raw.splitlines()[:3]).decode("utf-8")


def source_for(guide):
    rows = [
        r
        for r in search.extract(guide)
        if r["expected"] == ERROR
        and r["heading"] == SECTION
        and "module bad.constructor;" in r["source"]
    ]
    require(len(rows) == 1, "diagnostic fixture missing or ambiguous")
    return rows[0]["source"].encode()


def validate_context(raw, *, mode, binary, guide, source=None):
    doc = json.loads(raw, object_pairs_hook=search.unique)
    require(
        type(doc) is dict
        and doc.get("schema") == "semaprax.guide-context.v1"
        and doc.get("authority") == "none"
        and doc.get("mode") == mode
        and doc.get("compiler") == binary
        and doc.get("guide") == sha(guide)
        and type(doc.get("rows")) is list
        and search.encode(doc) == raw,
        "stale or malformed context",
    )
    for row in doc["rows"]:
        require(
            type(row) is dict
            and type(row.get("source")) is str
            and row.get("source_sha256") == sha(row["source"].encode()),
            "lesson row digest mismatch",
        )
    if mode == "diagnostic":
        require(
            all(row in search.extract(guide) for row in doc["rows"]),
            "lesson not in guide",
        )
        require(
            doc.get("code") == ERROR
            and doc.get("source_sha256") == sha(source)
            and any(
                row.get("expected") == ERROR
                and row.get("source", "").encode() == source
                for row in doc["rows"]
                if type(row) is dict
            ),
            "wrong diagnostic lesson",
        )
    else:
        require(
            doc.get("heading") == SECTION
            and type(doc.get("section")) is str
            and doc["section"].encode() == context.section(guide, SECTION)
            and doc["rows"] == search.extract(doc["section"].encode()),
            "wrong guide section",
        )
    return doc


def validate_compact_section(full, compact, *, binary, guide):
    original = validate_context(full, mode="section", binary=binary, guide=guide)
    reduced = json.loads(compact, object_pairs_hook=search.unique)
    expected = dict(original)
    expected["schema"] = "semaprax.guide-context-compact.v1"
    expected["rows"] = [
        {key: value for key, value in row.items() if key != "source"}
        for row in search.extract(original["section"].encode())
    ]
    require(
        reduced == expected and search.encode(reduced) == compact,
        "compact section differs from checked full context",
    )
    return reduced


def measure(compiler, ailang, scratch):
    require(
        all(p.is_absolute() and p.is_file() for p in (compiler, ailang))
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute tools and scratch required",
    )
    tracked = {
        "compiler": compiler,
        "ailang": ailang,
        "measurement": Path(__file__),
        "guide_context": ROOT / "scripts/guide_examples/context.py",
        "guide_search": ROOT / "scripts/guide_examples/search.py",
        "token_counter": ROOT / "benchmarks/cross-language-v1/repair_context/common.py",
        "tokenizer_loader": ROOT / "scripts/token_measurement.py",
        "cost_helper": ROOT / "benchmarks/cross-language-v1/kodo/measure_source.py",
        "hash_helper": ROOT / "benchmarks/cross-language-v1/kodo/verify.py",
    }
    hashes = {name: file_sha(path) for name, path in tracked.items()}
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    with tempfile.TemporaryDirectory(prefix="ailang-teaching-", dir=scratch) as root:
        work = Path(root)
        home = work / "home"
        home.mkdir()
        env = {
            "PATH": os.environ.get("PATH", os.defpath),
            "LC_ALL": "C",
            "HOME": str(home),
            "TMPDIR": str(work),
            "GOMAXPROCS": "1",
        }
        version = output([ailang, "--version"], work, env)
        require(version.startswith(b"AILANG v1.1.0\n"), "AILANG version")
        active = output([ailang, "prompt", "--version-active"], work, env)
        full = output([ailang, "prompt", "--source", "embedded"], work, env)
        compact = output(
            [ailang, "prompt", "--source", "embedded", "--compact"], work, env
        )
        guide = output([compiler, "help", "language", "all"], work, env)
        source = source_for(guide)
        fixture = work / "input.spx"
        fixture.write_bytes(source)
        section = context.generate(compiler, work, title=SECTION)
        section_compact = context.generate(compiler, work, title=SECTION, compact=True)
        lesson = context.generate(compiler, work, source=fixture, code=ERROR)
        section_doc = validate_context(
            section, mode="section", binary=hashes["compiler"], guide=guide
        )
        validate_compact_section(
            section, section_compact, binary=hashes["compiler"], guide=guide
        )
        lesson_doc = validate_context(
            lesson,
            mode="diagnostic",
            binary=hashes["compiler"],
            guide=guide,
            source=source,
        )
        require(fixture.read_bytes() == source, "diagnostic source drift")
        require(
            output([ailang, "--version"], work, env) == version
            and output([ailang, "prompt", "--version-active"], work, env) == active
            and output([ailang, "prompt", "--source", "embedded"], work, env) == full
            and output(
                [ailang, "prompt", "--source", "embedded", "--compact"], work, env
            )
            == compact
            and output([compiler, "help", "language", "all"], work, env) == guide
            and context.generate(compiler, work, title=SECTION) == section
            and context.generate(compiler, work, title=SECTION, compact=True)
            == section_compact
            and context.generate(compiler, work, source=fixture, code=ERROR) == lesson
            and fixture.read_bytes() == source,
            "teaching snapshot drift",
        )
    require(
        hashes == {name: file_sha(path) for name, path in tracked.items()},
        "tool or helper drift",
    )
    return {
        "schema": "semaprax.ailang-teaching-measurement.v1",
        "authority": "none",
        "tools": hashes,
        "tokenizers": pins,
        "ailang": {
            "version_sha256": sha(version),
            "active_prompt_version": active.decode("utf-8").strip(),
            "active_version_sha256": sha(active),
            "embedded_full": {
                "scope": "complete shipped prompt",
                "header": header(full),
                **cost(counter, full),
            },
            "embedded_compact": {
                "scope": "compact shipped prompt; may use a different prompt version",
                "header": header(compact),
                **cost(counter, compact),
            },
        },
        "semaprax": {
            "embedded_guide": {
                "scope": "complete embedded guide",
                "header": header(guide),
                **cost(counter, guide),
            },
            "section_receipt": {
                "scope": "complete checked section context JSON",
                "heading": SECTION,
                "section_sha256": sha(section_doc["section"].encode()),
                **cost(counter, section),
            },
            "compact_section_receipt": {
                "scope": "complete checked section context JSON without duplicated example source",
                "heading": SECTION,
                "section_sha256": sha(section_doc["section"].encode()),
                **cost(counter, section_compact),
            },
            "diagnostic_source": {
                "scope": "held negative source; not a response",
                **cost(counter, source),
            },
            "diagnostic_receipt": {
                "scope": "live-error-bound illustrative lesson JSON",
                "code": ERROR,
                "source_sha256": lesson_doc["source_sha256"],
                "example_digests": [row["source_sha256"] for row in lesson_doc["rows"]],
                **cost(counter, lesson),
            },
        },
        "nonclaims": [
            "different_content_and_wire_formats",
            "no_model_accuracy_or_token_billing_claim",
            "examples_are_not_source_repairs",
            "hashes_do_not_prove_build_provenance",
        ],
    }


def encode(doc):
    return (
        json.dumps(doc, indent=2, sort_keys=True, ensure_ascii=False) + "\n"
    ).encode()


def verify_receipt(prior, current):
    require(prior == encode(current), "stale or different measurement receipt")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        prior = None
        if args.verify:
            require(
                args.verify.is_file() and args.verify.stat().st_size <= MAX_OUTPUT,
                "invalid prior receipt",
            )
            prior = args.verify.read_bytes()
        doc = measure(args.compiler, args.ailang, args.scratch)
        if prior is not None:
            verify_receipt(prior, doc)
        sys.stdout.buffer.write(encode(doc))
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        RuntimeError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"teaching measurement refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
