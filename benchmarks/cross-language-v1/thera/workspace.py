"""Replay actual pull diagnostics, project deltas and checked reference pages."""

import argparse
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import incremental as inc
import resident
from incremental import (
    live,
    c,
    w,
    f,
    r,
    review,
    tool,
    encode,
    require,
    read,
    PRIOR,
    message,
    s,
)


def unpack(raw):
    header, data = raw.split(b"\r\n\r\n", 1)
    size = int(header.removeprefix(b"Content-Length: "))
    require(
        header == f"Content-Length: {size}".encode()
        and 0 < size <= 65536
        and size <= len(data),
        "invalid frame",
    )
    return (
        live.check.parse_json(data[:size].decode()),
        data[size:],
        raw[: len(header) + 4 + size],
    )


def pulls(work, tools, enc, language):
    compact = language == "compact"
    if compact:
        language = "semaprax"
    spx = language == "semaprax"
    server = (
        [
            sys.executable,
            "-I",
            "-S",
            "-B",
            c.ROOT / "scripts/editor_lsp/server.py",
            "--compiler",
            tools["compiler"],
            "--scratch",
            work,
        ]
        if spx
        else [tools["runtime"], tools["frontend"], "lsp"]
    )
    key = {"uri": "file:///probe." + ("spx" if spx else "thera")}
    valid = (
        'module probe;\n@id("app.main") fn main() -> i64 { 1 }\n'
        if spx
        else "fn main() -> Int { return 1; }\n"
    )
    broken = valid.replace("1", "missing")

    def run(previous=None):
        calls = [
            message(
                "initialize",
                dict(
                    processId=None,
                    rootUri=None,
                    capabilities=dict(textDocument=dict(diagnostic={})),
                    **(
                        dict(
                            initializationOptions=dict(
                                semapraxDiagnosticProfile="compact"
                            )
                        )
                        if compact
                        else {}
                    ),
                ),
                1,
            ),
            message("initialized", {}),
            message(
                "textDocument/didOpen",
                dict(
                    textDocument=dict(key, languageId=language, text=broken, version=1)
                ),
            ),
        ]
        for mid in range(2, 6):
            if mid == 4:
                calls.append(
                    message(
                        "textDocument/didChange",
                        dict(
                            textDocument=dict(key, version=2),
                            contentChanges=[dict(text=valid)],
                        ),
                    )
                )
            params = dict(textDocument=key)
            if previous and mid != 2:
                params["previousResultId"] = previous[0 if mid <= 4 else 1]
            calls.append(message("textDocument/diagnostic", params, mid))
        calls.extend([message("shutdown", None, 6), message("exit", None)])
        proc = subprocess.run(
            server,
            input=b"".join(calls),
            capture_output=True,
            timeout=40,
            cwd=work,
            env={"TMPDIR": str(work), "LC_ALL": "C", "PATH": "/usr/bin:/bin"},
        )
        require(
            proc.returncode == 0 and not proc.stderr and len(proc.stdout) < 131072,
            f"{language} LSP failure {proc.stderr[:160]!r}",
        )
        raw = proc.stdout
        responses = []
        frames = []
        while raw:
            packet, raw, frame = unpack(raw)
            require(
                packet["jsonrpc"] == "2.0" and packet["id"] == len(responses) + 1,
                "unexpected output",
            )
            frames.append(frame)
            responses.append(packet["result"])
        require(
            len(responses) == 6
            and responses[0]["capabilities"]["diagnosticProvider"]
            and responses[-1] is None,
            "incomplete session",
        )
        return responses[1:5], s.exchange(
            enc, [calls[i] for i in [3, 4, 6, 7]], frames[1:5]
        )

    # The first run measures repeated full requests. Replay with the actual
    # returned IDs and verify they still match both full results in that run.
    full, base = run()
    require(
        full[0] == full[1]
        and full[2] == full[3]
        and full[0]["items"]
        and not full[2]["items"],
        f"{language} full diagnostic drift",
    )
    ids = [full[i]["resultId"] for i in (0, 2)]
    delta, flow = run(ids)
    require(
        ids[0] != ids[1]
        and delta[::2] == full[::2]
        and delta[1::2] == [dict(kind="unchanged", resultId=i) for i in ids],
        "stale result",
    )
    require(not list(work.iterdir()), "LSP wrote files")
    return dict(valid=valid, broken=broken, full=base, delta=flow)


def thera_references(work, tools):
    files = {
        "core.thera": "pub fn add(left: Int, right: Int) -> Int { return left + right; }\n",
        "app.thera": "import 'core';\nfn main() -> Int { return core.add(1, 2); }\n",
        "other.thera": "import 'core';\nfn compute() -> Int { return core.add(2, 1); }\n",
        "unrelated.thera": "fn add() -> Int { return 7; }\n",
    }
    for name, text in files.items():
        (work / name).write_bytes(text.encode())
    doc = {"uri": (work / "core.thera").as_uri()}
    calls = [
        message(
            "initialize",
            dict(
                processId=None,
                rootUri=work.as_uri(),
                workspaceFolders=[dict(uri=work.as_uri(), name="probe")],
                capabilities={},
            ),
            1,
        ),
        message("initialized", {}),
        message(
            "textDocument/didOpen",
            dict(
                textDocument=dict(
                    doc, languageId="thera", version=1, text=files["core.thera"]
                )
            ),
        ),
    ]
    for i, include in enumerate((True, False), 2):
        calls.append(
            message(
                "textDocument/references",
                dict(
                    textDocument=doc,
                    position=dict(line=0, character=8),
                    context=dict(includeDeclaration=include),
                ),
                i,
            )
        )
    calls.extend([message("shutdown", None, 4), message("exit", None)])
    proc = subprocess.run(
        [tools["runtime"], tools["frontend"], "lsp"],
        input=b"".join(calls),
        capture_output=True,
        timeout=40,
        cwd=work,
        env={"TMPDIR": str(work), "LC_ALL": "C", "PATH": "/usr/bin:/bin"},
    )
    require(
        proc.returncode == 0 and not proc.stderr and len(proc.stdout) < 65536,
        "Thera reference failure",
    )
    raw = proc.stdout
    answers = []
    for i in range(1, 5):
        packet, raw, _ = unpack(raw)
        require(packet["id"] == i and "result" in packet, "unexpected reference output")
        if i not in (2, 3):
            continue
        found = []
        for item in packet["result"]:
            name = next(k for k in files if (work / k).as_uri() == item["uri"])
            start, end = item["range"]["start"], item["range"]["end"]
            line = files[name].splitlines()[start["line"]]
            require(
                start["line"] == end["line"]
                and line[start["character"] : end["character"]] == "add",
                "incorrect Thera span",
            )
            found.append([name, item["range"]])
        require(
            sorted(k for k, _ in found)
            == (
                ["app.thera", "core.thera", "other.thera"]
                if i == 2
                else ["app.thera", "other.thera"]
            ),
            f"Thera reference drift {found}",
        )
        answers.append(sorted(found))
    require(not raw, "trailing response")
    for name, text in files.items():
        require(read(work / name, 4096) == text.encode(), "Thera source drift")
        (work / name).unlink()
    return dict(files=files, including_declaration=answers[0], calls=answers[1])


def references(work, tools, enc):
    source = resident._sources()
    (work / "src").mkdir()
    for path, raw in source.items():
        (work / path).write_bytes(raw)
    prefix = ["query", "semaprax.toml", "references"]
    target = ["--id", "calculator.add"]
    path = "src/app.spx"
    position = ["--at", path, str(source[path].index(b"add(multiply"))]

    def query(args):
        raw = tool.invoke(tools["compiler"], work, prefix + args)
        return live.check.parse_json(raw.decode()), raw

    full, raw = query(target)
    at, by_position = query(position)
    require(
        at == full and full["next"] is None and full["total"] == 8,
        "selector disagreement",
    )
    for row in full["sites"]:
        data = source[row["path"]]
        require(
            c.digest(
                b"semaprax.semantic-review.source-digest.v1\0"
                + len(data).to_bytes(8, "little")
                + data
            )
            == row["source_digest"]
            and data[row["start"] : row["end"]].decode() == row["text"],
            "span drift",
        )
    pages = []
    requests = []
    rows = []
    cursor = None
    for _ in range(full["total"]):
        args = target + ["--max-bytes", "850"] + (["--after", cursor] if cursor else [])
        page, payload = query(args)
        require(
            len(payload) <= 850 and page["sites"] and page["offset"] == len(rows),
            "invalid page",
        )
        rows.extend(page["sites"])
        pages.append(payload)
        requests.append(tool.wire(prefix + args))
        cursor = page["next"]
        if cursor is None:
            break
    require(rows == full["sites"] and not cursor and len(pages) > 1, "page mismatch")
    old = live.check.parse_json(pages[0].decode())["next"]
    provider = work / resident.CORE
    provider.write_bytes(
        source[resident.CORE].replace(b"left + right", b"left - right")
    )
    stale = subprocess.run(
        [tools["compiler"], *prefix, *target, "--after", old],
        cwd=work,
        capture_output=True,
        timeout=40,
        env={"TMPDIR": str(work), "LC_ALL": "C"},
    )
    require(
        stale.returncode == 1 and not stale.stdout and b"SPX-G533" in stale.stderr,
        "stale cursor accepted",
    )
    provider.write_bytes(source[resident.CORE])
    for path, data in source.items():
        require(read(work / path, 4096) == data, "project drift")
        (work / path).unlink()
    (work / "src").rmdir()
    return dict(
        id=s.exchange(enc, [tool.wire(prefix + target)], [raw]),
        position=s.exchange(enc, [tool.wire(prefix + position)], [by_position]),
        pages=s.exchange(enc, requests, pages),
        stale="SPX-G533",
    )


def run(args):
    tools = {
        "compiler": args.compiler,
        "runtime": args.thera / "runtime/target/release/thera-rt",
        "frontend": args.frontend,
    }
    require(
        all(p.is_absolute() and p.is_file() for p in tools.values())
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute paths required",
    )

    def pins():
        live.inventory(args.thera, args.frontend)
        require(
            review._file_digest(c.HERE / "feedback.json") == PRIOR,
            "baseline archive drift",
        )
        scripts = (
            Path(__file__),
            Path(inc.__file__),
            Path(resident.__file__),
            *(
                p
                for p in (c.ROOT / "scripts/editor_lsp").glob("*.py")
                if not p.name.startswith("test_")
            ),
            Path(s.__file__),
            Path(r.__file__),
            Path(f.__file__),
            Path(w.__file__),
            Path(w.compact.__file__),
            Path(tool.__file__),
            c.HERE / "drafts.py",
        )
        return {k: review._file_digest(p) for k, p in tools.items()} | {
            "sdk": live.SDK,
            "baseline": PRIOR,
            "drivers": live.local_pins()
            | {str(p.relative_to(c.ROOT)): review._file_digest(p) for p in scripts},
        }

    before = pins()
    enc = c.encoders()
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        result = {
            "schema": "semaprax.thera.workspace.v1",
            "tools": before,
            "thera_revision": c.THERA,
            "pulls": {
                k: pulls(work, tools, enc, k) for k in ("thera", "semaprax", "compact")
            },
            "resident": resident.run(work, tools, enc),
            "references": references(work, tools, enc),
            "thera_references": thera_references(work, tools),
        }
        require(
            not list(work.iterdir()) and pins() == before,
            "unexpected write or tool drift",
        )
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "thera", "frontend", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        report = encode(run(args))
        if args.verify:
            require(report == read(args.verify, 1 << 20), "receipt drift")
        sys.stdout.buffer.write(report)
    except (
        ValueError,
        TypeError,
        OSError,
        KeyError,
        IndexError,
        subprocess.SubprocessError,
    ) as err:
        sys.exit(f"workspace comparison refused: {err}")
