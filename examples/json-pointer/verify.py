"""Replay independently marked token spans through a borrowed SEMAPRAX reader."""

import json
import os
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

PROJECT = Path(__file__).resolve().parent
REPO = PROJECT.parents[1]
SPX = Path(os.environ["SPX"]).resolve()
LIB = Path(os.environ["SPX_RLIB"]).resolve()


def run(*args, cwd=None, status=0):
    p = subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=90)
    if p.returncode != status:
        raise AssertionError((args, p.returncode, p.stdout, p.stderr))
    return p.stdout


def check_source(app):
    run(SPX, "fmt", PROJECT, "--check")
    assert run(SPX, "run", PROJECT) == "2\n"
    assert "project tests passed" in run(SPX, "test", PROJECT)

    def query(project):
        return run(SPX, "query", project, "--id", "pointer.", "--json")

    original = query(PROJECT)
    graph = json.loads(original)
    assert graph["schema"] == "semaprax.project-query.v1"
    rows = {r["id"]: r for r in graph["matches"]}
    assert set(rows) == {
        "pointer." + name
        for name in (
            "app.main",
            "tests.main",
            "lookup",
            "code",
            "unescape",
            "matches",
            "member",
            "array_index",
            "element",
        )
    }
    assert all(r["persistent"] and not r["effects"] for r in rows.values())
    lookup = rows["pointer.lookup"]
    assert (
        "(input: borrow Slice<u8>, path: borrow Slice<u8>) -> usize"
        in lookup["signature"]
    )
    assert "ensures result <= byte_len(input)" in lookup["signature"]
    assert lookup["called_by"] == ["pointer.app.main", "pointer.tests.main"]
    assert {"std.data.json.scan.is_unique", "std.data.json.utf8.is_utf8"} <= set(
        lookup["calls"]
    )

    shutil.copytree(PROJECT / "src", app / "src")
    shutil.copyfile(PROJECT / "semaprax.toml", app / "semaprax.toml")
    run(SPX, "fmt", app)
    for path in (PROJECT / "src").glob("*.spx"):
        assert path.read_bytes() == (app / "src" / path.name).read_bytes()
    assert query(app) == original

    entry = app / "src/app.spx"
    bad = entry.read_text().replace("array_as_slice(path)", "true")
    entry.write_text(bad)
    error = json.loads(run(SPX, "check", app, "--json", status=1))
    assert (error["code"], error["path"]) == ("SPX-T205", "src/app.spx"), error
    loc = error["location"]
    assert bad[loc["start"] : loc["end"]] == "true"


def successes():
    # Delimit the intended token explicitly, even when its bytes occur twice.
    yield " \n|42|\t", ""
    yield ' |{"a": 1}| ', ""
    yield '{"":|null|}', "/"
    yield '{"":{"":|[]|}}', "//"
    yield '{"a/b":{"m~n":|false|}}', "/a~1b/m~0n"
    yield '{"/":0,"~1":|true|}', "/~01"
    yield r'{"\u007e\/":|{}|}', "/~0~1"
    yield '{"%2F":|123|}', "/%2F"
    yield '{"01":|-1.20e+03|}', "/01"
    yield '{"-":|0|}', "/-"
    yield '{"18446744073709551616":|42|}', "/18446744073709551616"
    yield '[{"":|0|}]', "/0/"
    yield " [ 0, |[1, 2]| ] ", "/1"
    yield "[0,1,2,3,4,5,6,7,8,9,|10|]", "/10"
    yield '{"a":[{"x":5},{"x":|5|}]}', "/a/1/x"
    yield '[{"a":[|{"x": 1}|,{}]}]', "/0/a/0"
    yield r'{"x\u00e9":{"𝄞":|"\u0061\n"|}}', "/xé/𝄞"
    yield r'{"\uD834\uDD1E~":|"music"|}', "/𝄞~0"
    yield r'{"\u0000\b\f\n\r\t":|true|}', "/\0\b\f\n\r\t"
    yield r'{"\"\\ ":|null|}', '/"\\ '
    yield '{"é":{"é":|3|}}', "/é/e\u0301"
    yield "[" * 32 + "|4|" + "]" * 32, "/0" * 32


def refusals():
    for path in (
        "",
        "00",
        "01",
        "-",
        "-1",
        "+0",
        " 1",
        "1 ",
        "1.0",
        "2",
        "١",
        "18446744073709551616",
        "9" * 128,
    ):
        yield "[0,1]", "/" + path
    for path in (
        "a",
        "#/a",
        "/missing",
        "/a/",
        "/a/0",
        "/~",
        "/~2",
        "/~/",
        b"/\xff",
        b"/\xc0\xaf",
    ):
        yield '{"a":1,"~":2,"~2":3}', path
    yield '{"é":1}', "/e\u0301"
    yield '{"abc":1}', "/ab"
    yield '{"abc":1}', "/abcd"
    yield "[]", "/0"
    yield "{}", "/"
    yield "", ""
    yield "null true", ""
    yield "[" * 33 + "1" + "]" * 33, ""
    yield '{"a":1,"a":2}', ""
    for tail in (
        r'{"b":0,"\u0062":1}',
        r'{"𝄞":0,"\ud834\udd1e":1}',
        r'"\uD834"',
        r'"\uDD1E"',
        r'"\q"',
        "[1,]",
        "01",
        '"\n"',
    ):
        yield '{"a":1,"b":' + tail + "}", "/a"
    yield b'{"a":1,"b":"\xff"}', "/a"
    yield '{"a":1}x', "/a"


def cases():
    for marked, path in successes():
        prefix, token, suffix = marked.split("|")
        doc = prefix + token + suffix
        # Independently walk the decoded value and verify the marked boundary.
        current = json.loads(doc)
        for part in path.split("/")[1:]:
            name = part.replace("~1", "/").replace("~0", "~")
            current = current[int(name) if isinstance(current, list) else name]
        value, end = json.JSONDecoder().raw_decode(doc, len(prefix))
        assert value == current and end == len(prefix + token)
        yield doc.encode(), path.encode(), len(prefix.encode()), len(doc[:end].encode())
    for doc, path in refusals():
        raw = doc.encode() if isinstance(doc, str) else doc
        yield raw, path.encode() if isinstance(path, str) else path, len(raw), None


def array(raw):
    return ", ".join(f"{n}u8" for n in raw) or "0u8; 0"


def exercise(work, app):
    entry = app / "src/app.spx"
    source = """module pointer.app;
use function @id("pointer.lookup") from pointer as lookup;
use function @id("std.data.json.scan.value_end") from std.data.json.scan as value_end;

"""
    calls = []
    for i, (doc, path, start, end) in enumerate(cases(), 1):
        calls.append(f"case{i}()")
        check = f"start == {start}usize"
        if end is not None:
            check += f" && value_end(input, start, 32usize) == {end}usize"
        source += f"""@id("pointer.app.case{i}")
fn case{i}() -> i64
{{
    let document = [{array(doc)}];
    let path = [{array(path)}];
    let input = array_as_slice(document);
    let start = lookup(input, array_as_slice(path));
    if {check} {{ 0 }} else {{ {i} }}
}}

"""
    source += '@id("pointer.app.main")\nfn main() -> i64\n{\n    '
    entry.write_text(source + " + ".join(calls) + "\n}\n")
    run(SPX, "fmt", app)
    run(SPX, "fmt", app, "--check")
    result = run(SPX, "run", app)
    assert result == "0\n", result
    run(work / "emit", cwd=work)
    run("cc", "-std=c11", "-O2", "entry.c", "-lm", "-o", "native", cwd=work)
    result = run(work / "native")
    assert result == "0\n", result
    run("node", PROJECT / "wasm.mjs", work / "entry.wasm")
    print(f"{len(calls)} pointer cases passed on interpreter, native C and Core Wasm")


def main(work):
    app = work / "app"
    check_source(app)
    deps = LIB.parent if LIB.parent.name == "deps" else LIB.parent / "deps"
    run(
        "rustc",
        "--edition=2021",
        "-L",
        f"dependency={deps}",
        "--extern",
        f"semaprax={LIB}",
        REPO / "benchmarks/cross-language-v1/ailangcore/emit_entry.rs",
        "-o",
        work / "emit",
    )
    exercise(work, app)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run this verifier with Python assertions enabled")
    with TemporaryDirectory(dir=os.environ["TMPDIR"]) as scratch:
        main(Path(scratch))
