"""Measure formatter retention and refusal on paired local source fixtures."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "benchmarks/cross-language-v1/kodo"))
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import file_sha, require, sha  # noqa: E402

MARKERS = re.compile(rb"MARK_[A-Z0-9_]+")


def marker_sequence(source, comment):
    """Classify markers with a bounded string/line-comment scanner."""
    found = []
    state = "code"
    escaped = False
    i = 0
    while i < len(source):
        if state == "code" and source.startswith(comment, i):
            state = "comment"
            i += len(comment)
            continue
        byte = source[i]
        if state == "comment" and byte == 10:
            state = "code"
        elif state == "string":
            if escaped:
                escaped = False
            elif byte == 92:
                escaped = True
            elif byte == 34:
                state = "code"
        elif state == "code" and byte == 34:
            state = "string"
        match = MARKERS.match(source, i)
        if match:
            found.append((match.group(), state))
            i = match.end()
        else:
            i += 1
    return found


def exact_markers(original, formatted, comment):
    expected = marker_sequence(original, comment)
    names = [name for name, _ in expected]
    return (
        bool(expected)
        and len(names) == len(set(names))
        and marker_sequence(formatted, comment) == expected
    )


def repeated_comment_count(source, comment):
    return sum(
        line.strip() == comment + b" repeated phrase" for line in source.splitlines()
    )


def repeated_comments_exact(original, formatted, comment):
    count = repeated_comment_count(original, comment)
    return count == 2 and repeated_comment_count(formatted, comment) == count


def require_control(before, rc, language, unchanged, out):
    require(
        before["exit"] == 1 and before["valid"] is False,
        "invalid control did not fail check",
    )
    require(rc == (3 if language == "ailang" else 1), "invalid control formatter exit")
    require(unchanged and not out, "invalid control changed source or published output")


def refusal_excerpt(stderr):
    limit = 512
    return {
        "text": stderr[:limit].decode("utf-8", errors="replace"),
        "truncated": len(stderr) > limit,
    }


def fixtures():
    # The string markers are deliberately distinct from actual comment markers.
    ailang = (
        b"-- MARK_HEADER\nmodule sample\n-- MARK_DECL\n"
        b"export pure func answer() -> int {\n"
        b'  -- MARK_INNER\n  let s = "-- MARK_STRING";\n'
        b"  0 -- MARK_TRAIL\n}\n-- MARK_END\n"
    )
    semaprax = (
        b"// MARK_HEADER\nmodule sample;\n// MARK_DECL\n"
        b'@id("app.main") fn main() -> i64 {\n'
        b'  // MARK_INNER\n  let s = "// MARK_STRING";\n'
        b"  0 // MARK_TRAIL\n}\n// MARK_END\n"
    )
    for name, a, s in (
        (
            "simple",
            b"-- MARK_HEADER\nmodule sample\nexport pure func answer() -> int { 42 }\n",
            b'// MARK_HEADER\nmodule sample;\n@id("app.main") fn main() -> i64 { 42 }\n',
        ),
        (
            "nested",
            b"module sample\nexport pure func answer() -> int {\n  if true then {\n    -- MARK_NESTED\n    1\n  } else { 0 }\n}\n",
            b'module sample;\n@id("app.main") fn main() -> i64 {\n  if true {\n    // MARK_NESTED\n    1\n  } else { 0 }\n}\n',
        ),
        (
            "duplicate_comments",
            b"module sample\nexport pure func answer() -> int {\n  -- repeated phrase\n  let x = 1;\n  -- repeated phrase\n  x\n}\n",
            b'module sample;\n@id("app.main") fn main() -> i64 {\n  // repeated phrase\n  let x = 1;\n  // repeated phrase\n  x\n}\n',
        ),
        (
            "without_end",
            ailang.removesuffix(b"-- MARK_END\n"),
            semaprax.removesuffix(b"// MARK_END\n"),
        ),
        (
            "only_end",
            b"module sample\nexport pure func answer() -> int { 42 }\n-- MARK_END\n",
            b'module sample;\n@id("app.main") fn main() -> i64 { 42 }\n// MARK_END\n',
        ),
        ("internal_lf", ailang, semaprax),
        (
            "internal_crlf",
            ailang.replace(b"\n", b"\r\n"),
            semaprax.replace(b"\n", b"\r\n"),
        ),
        (
            "parse_refusal",
            b"module sample\n-- MARK_BAD\nexport pure func main( -> int { 0 }\n",
            b'module sample;\n// MARK_BAD\n@id("app.main") fn main( -> i64 { 0 }\n',
        ),
    ):
        yield name, a, s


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
            timeout=30,
        )
        require(out.tell() <= 4 * 1024 * 1024 and err.tell() <= 65536, "output bound")
        out.seek(0)
        err.seek(0)
        return result.returncode, out.read(), err.read()


def check(tool, language, path, work, env):
    argv = (
        [tool, "ai-check", "--no-verify", path.name]
        if language == "ailang"
        else [tool, "check", path.name]
    )
    rc, out, err = invoke(argv, work, env)
    if language == "ailang":
        try:
            data = json.loads(out)
            valid = data["check"]["passed"]
            require(type(valid) is bool, "AILANG check status")
        except (ValueError, KeyError, TypeError):
            valid = None
    else:
        valid = rc == 0
    return {
        "exit": rc,
        "valid": valid,
        "stdout_sha256": sha(out),
        "stderr_sha256": sha(err),
    }


def observe(tool, language, source, work, env, counter, expected_valid):
    path = work / ("sample.ail" if language == "ailang" else "sample.spx")
    path.write_bytes(source)
    before = check(tool, language, path, work, env)
    if expected_valid:
        require(
            before["exit"] == 0 and before["valid"] is True,
            "valid fixture did not pass its source check",
        )
    require(path.read_bytes() == source, "check modified source")
    args = [tool, "fmt", path.name]
    rc, out, err = invoke(args, work, env)
    after_file = path.read_bytes()
    if language == "ailang":
        require(after_file == source, "AILANG stdout formatter modified source")
        formatted = out if rc == 0 else None
    else:
        formatted = after_file if rc == 0 else None
        if rc != 0:
            require(after_file == source, "refused formatter modified source")
    if not expected_valid:
        require_control(before, rc, language, after_file == source, out)
    result = {
        "input": cost(counter, source),
        "check_before": before,
        "exit": rc,
        "stdout": cost(counter, out),
        "stderr": cost(counter, err),
        "refused_source_unchanged": rc != 0 and after_file == source,
        "refusal_detail": refusal_excerpt(err) if rc != 0 else None,
    }
    if formatted is None:
        result.update(
            {
                "formatted": None,
                "markers_exact": None,
                "second_pass_stable": None,
                "check_after": None,
                "repeated_comments_exact": None,
            }
        )
        return result
    path.write_bytes(formatted)
    checked = check(tool, language, path, work, env)
    require(path.read_bytes() == formatted, "recheck modified source")
    rc2, out2, err2 = invoke(args, work, env)
    if language == "ailang":
        require(path.read_bytes() == formatted, "second stdout format modified source")
        second = out2 if rc2 == 0 else None
    else:
        second = path.read_bytes() if rc2 == 0 else None
        if rc2 != 0:
            require(path.read_bytes() == formatted, "second refusal modified source")
    comment = b"--" if language == "ailang" else b"//"
    repeats = repeated_comment_count(source, comment)
    result.update(
        {
            "formatted": cost(counter, formatted),
            "markers_exact": exact_markers(source, formatted, comment)
            if marker_sequence(source, comment)
            else None,
            "repeated_comments_exact": repeated_comments_exact(
                source, formatted, comment
            )
            if repeats
            else None,
            "second_exit": rc2,
            "second_pass_stable": second == formatted,
            "second_stdout": cost(counter, out2),
            "second_stderr": cost(counter, err2),
            "check_after": checked,
        }
    )
    return result


def measure(compiler, ailang, scratch):
    require(
        all(p.is_absolute() and p.is_file() for p in (compiler, ailang))
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute tools and scratch required",
    )
    hashes = {
        "compiler": file_sha(compiler),
        "ailang": file_sha(ailang),
        "script": file_sha(Path(__file__)),
    }
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    with tempfile.TemporaryDirectory(prefix="ailang-format-", dir=scratch) as root:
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
        rc, version, err = invoke([ailang, "--version"], work, env)
        require(
            rc == 0 and not err and version.startswith(b"AILANG v1.1.0\n"),
            "AILANG version",
        )
        cases = []
        for name, a, s in fixtures():
            cases.append(
                {
                    "case": name,
                    "ailang": observe(
                        ailang, "ailang", a, work, env, counter, name != "parse_refusal"
                    ),
                    "semaprax": observe(
                        compiler,
                        "semaprax",
                        s,
                        work,
                        env,
                        counter,
                        name != "parse_refusal",
                    ),
                }
            )
    require(
        hashes
        == {
            "compiler": file_sha(compiler),
            "ailang": file_sha(ailang),
            "script": file_sha(Path(__file__)),
        },
        "tool drift",
    )
    return {
        "schema": "semaprax.ailang-formatting.v2",
        "tools": hashes,
        "ailang_version_sha256": sha(version),
        "tokenizers": pins,
        "cases": cases,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            measure(args.compiler, args.ailang, args.scratch), indent=2, sort_keys=True
        )
    )
