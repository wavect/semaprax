"""Measure multi-match work on identical UTF-8 bytes from the repository root."""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import tempfile
import time

BASE = "bb1d81392644db06cffc817c5d91a37f93d1bc6a"
PACKAGE = Path("std/regex/src/regex.spx")
AILANG = "ddc2837c53bb51325b81c0e50191119b86c886bcbf22ca44e13c98ac6721bb10"
DRIVER = Path(__file__).resolve().with_suffix(".mjs")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def invoke(*args, **kwargs):
    return subprocess.check_output(args, timeout=120, **kwargs).decode().strip()


def ailang(binary, directory, pattern, text, expected):
    (directory / "probe.ail").write_text(f"""module probe
import std/regex (compile, findAll)
import std/list (length, map)
pure func count() -> int = match compile("{pattern}") {{
  Ok(r) => length(findAll(r, "{text}")), Err(e) => -1 }}
export pure func spans() -> [(int,int)] = match compile("{pattern}") {{
  Ok(r) => map(\\m. (m.start,m.end),findAll(r, "{text}")), Err(e) => [] }}
export pure func startup() -> int = 0
export pure func once() -> int = count()
export pure func four() -> int = count() + count() + count() + count()
""", encoding="utf-8")
    profile = f"""(version 1)
(allow default)
(deny network*)
(deny file-read-data (subpath "/Users") (subpath "/Volumes"))
(allow file-read-data (literal {json.dumps(str(binary))}) (subpath {json.dumps(str(directory))}))
(deny file-write*)
(allow file-write* (subpath {json.dumps(str(directory))}) (literal "/dev/null"))"""
    env = dict(HOME=str(directory), TMPDIR=str(directory), XDG_CACHE_HOME=str(directory),
               GOMAXPROCS="1", PATH="/usr/bin:/bin", LC_ALL="C")

    def run(entry):
        return invoke("/usr/bin/sandbox-exec", "-p", profile, binary, "run",
                      "--entry", entry, "probe.ail", cwd=directory, env=env)

    offsets = [0]
    for char in text:
        offsets.append(offsets[-1] + len(char.encode()))
    spans = ast.literal_eval(run("spans"))
    if any(not 0 <= a <= b <= len(text) for a, b in spans):
        raise ValueError(spans)
    if [(offsets[a], offsets[b]) for a, b in spans] != expected:
        raise ValueError((pattern, spans, expected))
    samples = {"startup": [], "once": [], "four": []}
    for _ in range(3):
        for entry, count in zip(samples, [0, 1, 4]):
            start = time.perf_counter_ns()
            actual = run(entry)
            samples[entry].append((time.perf_counter_ns() - start) / 1e6)
            if int(actual) != count * len(expected):
                raise ValueError(actual)
    return samples


def measure(compiler, directory, source, pattern, text, expected, stride, width, scratch):
    program = source.decode() + f"""
@id("bench.main")
fn main() -> i64 {{
    let source = str"{pattern}";
    let text = str"{text}";
    let parsed = compile(str_as_bytes(source));
    let found = find_all(parsed, str_as_bytes(text), 65537, 8000000);
    let mut i = 0;
    let mut ok = match_fault(found) == 0 && match_count(found) == {len(expected)};
    while i < match_count(found) {{
        ok = ok && capture_start(found, i, 0) == i * {stride} && capture_end(found, i, 0) == i * {stride} + {width};
        i = i + 1;
        0
    }}
    if ok {{ work_used(found) }} else {{ -1 }}
}}
"""
    directory.mkdir()
    (directory / "probe.spx").write_text(program, encoding="utf-8")
    invoke(compiler, "build", "probe.spx", "--target", "web", "-o", "out", cwd=directory)
    result = json.loads(invoke("node", DRIVER, directory / "out", cwd=directory))
    # Exactly three explicit byte buffers. No capture groups in these fixtures.
    for size in (6576, scratch):
        if f"bytes_zeroed({size}usize)" not in program:
            raise ValueError("update the buffer accounting")
    result["payload_bytes"] = [6576, scratch, 18 + 6 * (len(text.encode()) + 1)]
    return result


def main():
    parser = argparse.ArgumentParser()
    for name in ("semaprax", "scratch", "ailang"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    binary = args.ailang.resolve()
    if digest(binary.read_bytes()) != AILANG:
        raise ValueError("expected AILANG v1.10.0 macOS arm64")
    sources = {"before": (subprocess.check_output(["git", "show", f"{BASE}:{PACKAGE}"]), 115440),
               "after": (PACKAGE.read_bytes(), 117360)}
    rows = []
    with tempfile.TemporaryDirectory(dir=args.scratch.resolve()) as tmp:
        folder = Path(tmp)
        for n in (16, 32, 64, 128):
            for pattern, unit, width in [("a.*z|a", "a", 1), ("é[0-9]", "é7;", 3), ("b*", "é", 0)]:
                text = unit * n
                stride = len(unit.encode())
                # A closed-form oracle from the record layout, independent of both matchers.
                expected = [(i * stride, i * stride + width) for i in range(n + (width == 0))]
                row = dict(pattern=pattern, unit=unit, n=n, spans=len(expected),
                           text_sha256=digest(text.encode()))
                row["ailang_process_ms"] = ailang(binary, folder, pattern, text, expected)
                for label, (source, size) in sources.items():
                    row[label] = measure(args.semaprax.resolve(), folder / f"{label}{len(rows)}",
                                         source, pattern, text, expected, stride, width, size)
                rows.append(row)
    print(json.dumps(dict(baseline=BASE, platform=platform.platform(), node=invoke("node", "-v"),
                          ailang_sha256=AILANG, semaprax_sha256=digest(args.semaprax.read_bytes()),
                          sources={k: digest(v[0]) for k, v in sources.items()}, cases=rows),
                     ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
