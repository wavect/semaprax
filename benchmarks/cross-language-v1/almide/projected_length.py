"""Count native String construction work during repeated record field reads."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve()
READS = 100
OPERANDS = {
    "direct": "string_len(pair.left)",
    "view": "str_len_bytes(string_as_str(pair.left))",
    "copy": "consume(pair.left)",
}
FLAGS = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-Wno-tautological-compare"]
MARK = re.compile(
    rb"^ +spx_status = spx_decl_" + b"probe.mark".hex().encode()
    + rb"\(spx_ctx, [^;\n]+, &spx_internal_\d+\);$", re.M
)


def require(ok, detail):
    if not ok:
        raise ValueError(detail)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def source(mode, size):
    payload = "é\0" + "x" * (size - 4) + "!"
    require(len(payload.encode()) == size, "payload length")
    literal = payload.replace("\0", r"\u{0}")
    reads = f"    total = total + {OPERANDS[mode]};\n" * READS
    # Preserve the exact #3208 direct and view sources, including whitespace.
    helper = ('@id("probe.consume")\nfn consume(text: string) -> i64 { string_len(text) }\n\n'
              if mode == "copy" else "")
    return f'''module probe;

@id("probe.pair")
record Pair {{
    @id("probe.left") left: string,
    @id("probe.right") right: string,
}}

@id("probe.mark")
fn mark(n: i64) -> i64 {{ n }}

{helper}@id("app.main")
fn main() -> i64 {{
    let pair = Pair {{ left: "{literal}", right: "held" }};
    let mut total = mark(0);
{reads}    let seen = mark(total);
    if pair.left == "{literal}" && pair.right == "held" {{ seen }} else {{ -1 }}
}}
'''.encode()


def instrument(raw):
    clone = b"    return spx_string_from_literal(spx_source, spx_string_length_v10(spx_source));"
    alloc = (b"malloc(\n        offsetof(struct spx_string_v10, data) + (size_t)spx_len + 1u\n"
             b"    )")
    copy = b"if (spx_len != UINT64_C(0)) memcpy(spx_value->data, spx_data, (size_t)spx_len);"
    start = b"static __attribute__((unused)) char *spx_string_from_literal("
    for anchor in (start, alloc, copy, clone):
        require(raw.count(anchor) == 1, f"String runtime drift: {anchor!r}")
    require(raw.index(start) < raw.index(alloc) < raw.index(copy) < raw.index(clone),
            "unexpected constructor order")
    counters = b"""static unsigned long long probes, requests, requested, copied;
static int tracking;
static void *probe_request(size_t bytes) {
    if (tracking) { ++requests; requested += bytes; }
    return malloc(bytes);
}
"""
    raw = raw.replace(start, counters + start)
    raw = raw.replace(alloc, alloc.replace(b"malloc(", b"probe_request("))
    raw = raw.replace(copy, copy + b"\n    if (tracking) copied += spx_len;")
    raw = raw.replace(clone, b"    if (tracking) ++probes;\n" + clone)
    marks = list(MARK.finditer(raw))
    require(len(marks) == 2, "expected exactly two probe.mark calls")
    begin, end = marks[0].end(), marks[1].start()
    return (raw[:begin] + b"\n    tracking = 1;" + raw[begin:end]
            + b'    tracking = 0;\n    printf("%llu %llu %llu %llu\\n", '
              b'probes, requests, requested, copied);\n' + raw[end:])


def wrap(work, clang, args):
    # Only the single-file build's private child PATH contains this shim.
    require(args[:-3] == FLAGS and args[-2] == "-o" and Path(args[-3]).name == "source.c",
            f"unexpected native invocation: {args}")
    raw = Path(args[-3]).read_bytes()
    with (work / "raw.c").open("xb") as file:
        file.write(raw)
    measured = work / "measured.c"
    measured.write_bytes(instrument(raw))
    os.execv(clang, [clang, FLAGS[0], "-O0", *FLAGS[2:], str(measured), "-o", args[-1]])


def measure(work, compiler, clang, mode, size):
    work.mkdir()
    src = work / "case.spx"
    src.write_bytes(source(mode, size))
    shim = work / "clang"
    command = [sys.executable, "-IB", str(HERE), "--wrap", str(work), clang]
    shim.write_text('#!/bin/sh\nexec ' + shlex.join(command) + ' "$@"\n')
    shim.chmod(0o700)
    env = dict(os.environ, TMPDIR=str(work), CLANG_MODULE_CACHE_PATH=str(work / "cache"))
    build = subprocess.run(
        [compiler, "build", "case.spx", "--target", "native", "-o", "probe"],
        env=dict(env, PATH=str(work) + os.pathsep + env["PATH"]), cwd=work,
        capture_output=True, timeout=120,
    )
    row = dict(mode=mode, utf8_bytes=size, source_sha256=sha(src))
    if build.returncode:
        message = (build.stdout + build.stderr).decode(errors="replace")
        require(build.returncode > 0 and not (work / "raw.c").exists()
                and re.search(r"SPX-(?!I|B10[12])\w\d{3}", message), message[:1500])
        return dict(row, status="refused", exit=build.returncode, detail=message[:1000])
    row.update(emitted_sha256=sha(work / "raw.c"), measured_sha256=sha(work / "measured.c"))
    result = subprocess.run([work / "probe"], env=env, cwd=work, capture_output=True, timeout=20)
    require(result.returncode == 0 and not result.stderr, (row, result.returncode, result.stderr))
    match = re.fullmatch(rb"(\d+) (\d+) (\d+) (\d+)\n(\d+)\n", result.stdout)
    require(match, (row, result.stdout))
    clones, requests, requested, copied, total = map(int, match.groups())
    require(total == READS * size, (row, total))
    # The consuming call copies through string_from_str, not spx_string_clone.
    # Check every allocation and byte even if the clone helper was never called.
    expected = READS if mode == "copy" else 0
    require(clones == 0 and requests == expected and copied == expected * size
            and requested == copied + 9 * requests,
            (row, clones, requests, requested, copied))
    return dict(row, status="ok", total=total, clone_calls=clones, string_requests=requests,
                requested_bytes=requested, copied_payload_bytes=copied)


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    args = parser.parse_args()
    require(args.compiler.is_absolute() and args.scratch.is_absolute(), "use absolute paths")
    clang = shutil.which("clang")
    require(clang and Path(clang).is_absolute(), "need installed clang")
    baseline = json.loads(HERE.with_name("projected-length.json").read_bytes())
    require(baseline["reads"] == READS, "historical read count changed")
    for mode in ("direct", "view"):
        for size in (32, 16384):
            expected = [row["source_sha256"] for row in baseline["cases"]
                        if row["mode"] == mode and row["utf8_bytes"] == size]
            require(expected == [hashlib.sha256(source(mode, size)).hexdigest()],
                    (mode, size, "source differs from #3208"))
    compiler = sha(args.compiler)
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        rows = [measure(Path(root) / f"{mode}-{size}", args.compiler, clang, mode, size)
                for size in (32, 16384) for mode in OPERANDS]
    require(compiler == sha(args.compiler), "compiler changed")
    print(json.dumps(dict(compiler_sha256=compiler, driver_sha256=sha(HERE), reads=READS,
                          clang=subprocess.check_output([clang, "--version"], text=True).splitlines()[0],
                          flags=[FLAGS[0], "-O0", *FLAGS[2:]], cases=rows), indent=2))
    return int(any(row["status"] != "ok" for row in rows))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--wrap"]:
        wrap(Path(sys.argv[2]), sys.argv[3], sys.argv[4:])
    sys.exit(main())
