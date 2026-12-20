"""Observe two live example-discovery workflows and their complete byte costs."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "scripts/guide_examples"))
sys.path.insert(0, str(HERE.parents[1] / "repair_context"))
import search  # noqa: E402
from common import PINNED_TOKENIZERS, TokenCounter  # noqa: E402


def require(value, message):
    if not value:
        raise ValueError(message)


def cost(counter, data):
    return {
        "bytes": len(data),
        "sha256": search.digest(data),
        **{name: counter.count(data, name) for name in PINNED_TOKENIZERS},
    }


def extract_show(data):
    lines = data.decode("utf-8").splitlines()
    separator = "─" * 60
    boundaries = [i for i, line in enumerate(lines) if line == separator]
    require(
        len(boundaries) >= 2 and boundaries[1] > boundaries[0], "invalid show output"
    )
    source = ("\n".join(lines[boundaries[0] + 1 : boundaries[1]]) + "\n").encode()
    require(
        b"export func fibonacci" in source
        and b"module examples/runnable/contracts/" in source,
        "unexpected AILANG example",
    )
    return source


def measure(compiler, ailang, work):
    require(
        work.is_absolute() and work.is_dir() and not any(work.iterdir()),
        "fresh work directory required",
    )
    counters = HERE.parents[1] / "repair_context/common.py"
    tools = {
        "counters": search.file_digest(counters),
        "compiler": search.file_digest(compiler),
        "ailang": search.file_digest(ailang),
        "helper": search.file_digest(ROOT / "scripts/guide_examples/search.py"),
        "script": search.file_digest(Path(__file__).resolve()),
    }
    counter = TokenCounter()
    pins = [counter.identity(name) for name in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins),
        "unexpected tokenizer version",
    )
    env = {
        "LC_ALL": "C",
        "HOME": str(work),
        "TMPDIR": str(work),
        "GOMAXPROCS": "1",
        "GOMEMLIMIT": "384MiB",
    }

    def call(args):
        with (
            tempfile.TemporaryFile(dir=work) as out,
            tempfile.TemporaryFile(dir=work) as err,
        ):
            proc = subprocess.run(
                args,
                cwd=work,
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=out,
                stderr=err,
                timeout=60,
            )
            out.seek(0)
            err.seek(0)
            stdout, stderr = out.read(2 * 1024 * 1024 + 1), err.read(65537)
        require(
            len(stdout) <= 2 * 1024 * 1024 and len(stderr) <= 65536,
            "output exceeds limit",
        )
        return subprocess.CompletedProcess(args, proc.returncode, stdout, stderr)

    def observation(argv, proc):
        return dict(
            request=cost(counter, search.encode(argv)),
            exit=proc.returncode,
            stdout=cost(counter, proc.stdout),
            stderr=cost(counter, proc.stderr),
        )

    argv = [str(ailang), "examples", "search", "--json", "--limit", "3", "recursion"]
    found = call(argv)
    require(found.returncode == 0 and not found.stderr, "AILANG example search refused")
    result = json.loads(found.stdout)
    require(
        type(result) is list and result and len(result) <= 3,
        "no bounded AILANG results",
    )
    first = result[0]
    require(
        type(first) is dict
        and first.get("path") == "contracts/per_function_depth_verify.ail",
        "AILANG search selection drift",
    )
    path = first["path"]
    require(
        re.fullmatch(r"[A-Za-z0-9_./-]+\.ail", path) and ".." not in path.split("/"),
        "invalid result path",
    )
    show_argv = [str(ailang), "examples", "show", path]
    shown = call(show_argv)
    require(shown.returncode == 0 and not shown.stderr, "AILANG example show refused")
    source = extract_show(shown.stdout)
    (work / "example.ail").write_bytes(source)
    check_argv = [
        str(ailang),
        "ai-check",
        "--no-verify",
        "--relax-modules",
        "example.ail",
    ]
    checked = call(check_argv)
    payload = json.loads(checked.stdout)
    require(
        checked.returncode == 0
        and payload.get("check", {}).get("passed") is True
        and payload.get("check", {}).get("error_count") == 0
        and payload.get("verify", {}).get("outcome") == "not_requested",
        "AILANG example failed typecheck",
    )
    require((work / "example.ail").read_bytes() == source, "AILANG source drift")
    missing_argv = [
        str(ailang),
        "examples",
        "search",
        "--json",
        "--limit",
        "3",
        "zzzxxyyqqnonexistent",
    ]
    missing = call(missing_argv)
    require(
        missing.returncode == 0
        and not missing.stderr
        and json.loads(missing.stdout) is None,
        "AILANG empty result mismatch",
    )
    internal = []
    original_invoke = search.invoke

    def recording(argv, root, limit=search.MAX_GUIDE):
        status, out, err = original_invoke(argv, root, limit)
        internal.append(
            {
                "request": cost(counter, search.encode([str(x) for x in argv])),
                "exit": status,
                "stdout": cost(counter, out),
                "stderr": cost(counter, err),
            }
        )
        return status, out, err

    def guide(query):
        args = [
            sys.executable,
            "-I",
            "-B",
            str(ROOT / "scripts/guide_examples/search.py"),
            "--compiler",
            str(compiler),
            "--scratch",
            str(work),
            "--query",
            query,
            "--max-bytes",
            "8192",
        ]
        result = call(args)
        require(result.returncode == 0 and not result.stderr, "guide search failed")
        full = search.generate(compiler, query, "positive", work, run=recording)
        require(
            search.page(full, None, 8192) == result.stdout, "live page replay differs"
        )
        return full, observation(args, result)

    full, hit = guide("flow.digit_sum")
    doc = json.loads(full)
    require(
        doc["total"] == 1 and "fn digit_sum" in doc["rows"][0]["source"],
        "SEMAPRAX selection drift",
    )
    shared = []
    for query in ("control flow", "recursion", "flow.digit_sum"):
        shared_argv = [
            str(ailang),
            "examples",
            "search",
            "--json",
            "--limit",
            "3",
            query,
        ]
        result = call(shared_argv)
        require(result.returncode == 0 and not result.stderr, "matched query refused")
        matches = json.loads(result.stdout)
        require(
            matches is None or type(matches) is list and len(matches) <= 3,
            "matched query result shape",
        )
        checked_full, checked_wire = guide(query)
        shared.append(
            {
                "query": query,
                "ailang": observation(shared_argv, result),
                "ailang_paths": [r["path"] for r in matches or []],
                "semaprax": checked_wire,
                "semaprax_total": json.loads(checked_full)["total"],
            }
        )
    no_match, miss = guide("zzzxxyyqqnonexistent")
    require(json.loads(no_match)["total"] == 0, "SEMAPRAX empty result mismatch")
    require(
        search.file_digest(compiler) == tools["compiler"]
        and search.file_digest(ailang) == tools["ailang"]
        and search.file_digest(ROOT / "scripts/guide_examples/search.py")
        == tools["helper"]
        and search.file_digest(Path(__file__).resolve()) == tools["script"]
        and search.file_digest(counters) == tools["counters"],
        "tool drift",
    )
    return dict(
        schema="semaprax.ailang-discovery-observation.v1",
        authority="none",
        tools=tools,
        tokenizers=pins,
        shared_queries=shared,
        task="Compare a recursion search with a known-ID guide lookup, then issue identical literal queries.",
        ailang={
            "search": observation(argv, found),
            "show": observation(show_argv, shown),
            "check": observation(check_argv, checked),
            "no_match": observation(missing_argv, missing),
            "selected": path,
            "source": cost(counter, source),
        },
        semaprax={
            "query": "flow.digit_sum",
            "hit": hit,
            "no_match": miss,
            "full": cost(counter, full),
            "internal_compiler_calls": internal,
        },
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch required",
        )
        with tempfile.TemporaryDirectory(
            prefix="discovery-pair-", dir=args.scratch
        ) as root:
            result = measure(args.compiler, args.ailang, Path(root))
        sys.stdout.buffer.write(search.encode(result))
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"discovery observation refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
