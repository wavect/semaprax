"""Exercise one trusted Thera server over Content-Length framed JSON-RPC."""

import json
import argparse
import tempfile
import sys
import subprocess
from pathlib import Path


sys.path.insert(0, str(Path(__file__).resolve().parent))
import sessions as s
from sessions import live, c, w, f, r, review, tool, encode, require, read, PRIOR


def message(method, params, mid=None):
    row = {"jsonrpc": "2.0", "method": method, "params": params}
    if mid is not None:
        row["id"] = mid
    raw = json.dumps(row, ensure_ascii=False, separators=(",", ":")).encode()
    return f"Content-Length: {len(raw)}\r\n\r\n".encode() + raw


THERA_NAMES = """struct A { let n: Int; }
impl A { pub fn get(self) -> Int { return self.n; } pub fn other(self) -> Int { return 7; } }
struct B { let n: Int; }
impl B { pub fn get(self) -> Int { return self.n; } }
fn main() -> Int { let a = A { n: 1 }; let b = B { n: 2 };
    return a.get() + b.get();
}
"""

LOCAL_NAMES = """module names;
@id("a") class A { @id("a.n") n: i64,
    @id("a.get") fn get(self: A) -> i64 { self.n }
    @id("a.other") fn other(self: A) -> i64 { 7 }
}
@id("b") class B { @id("b.n") n: i64,
    @id("b.get") fn get(self: B) -> i64 { self.n }
}
@id("app.main") fn main() -> i64 { let a = A { n: 1 }; let b = B { n: 2 };
    a.get() + b.get()
}
"""


def rename(work, tools, replies):
    results = {}
    for name, value in zip(("fetch", "other"), replies[8:10], strict=True):
        if value is None or "changes" not in value:
            require(name == "other", f"unexpected rename refusal {value}")
            results[name] = None
            continue
        changes = value["changes"]
        require(set(changes) == {"file:///fixture/names.thera"}, "wrong file")
        lines = THERA_NAMES.splitlines(keepends=True)
        for edit in changes["file:///fixture/names.thera"]:
            a, b = edit["range"]["start"], edit["range"]["end"]
            line = lines[a["line"]]
            require(
                a["line"] == b["line"]
                and line[a["character"] : b["character"]] == "get"
                and edit["newText"] == name,
                "wrong symbol",
            )
            lines[a["line"]] = line[: a["character"]] + name + line[b["character"] :]
        candidate = "".join(lines)
        require(
            candidate
            == THERA_NAMES.replace("fn get", "fn " + name, 1).replace(
                "a.get", "a." + name
            ),
            f"receiver mismatch {changes}",
        )
        path = work / "names.thera"
        path.write_text(candidate)
        status, out, err = live.invoke(work, tools, "check", path.name)
        require(
            status == int(name == "other")
            and not err
            and read(path, 4096) == candidate.encode(),
            f"unexpected rename recheck {out[:240]!r}",
        )
        path.unlink()
        results[name] = [candidate, status, out.decode()]
    raw = LOCAL_NAMES.encode()
    args = ("editor-buffer", "rename", "a.get")
    preview = live.check.parse_json(
        tool.invoke(tools["compiler"], work, (*args, "fetch"), raw).decode()
    )
    plan = preview["projection"]
    require(
        preview["source_sha256"] == c.digest(raw)
        and len(plan["edits"]) == 2
        and plan["replacement"] == "fetch",
        "invalid preview",
    )
    candidate = raw
    for change in reversed(plan["edits"]):
        candidate = candidate[: change["start"]] + b"fetch" + candidate[change["end"] :]
    require(
        c.digest(candidate) == plan["candidate_sha256"]
        and candidate
        == raw.replace(b"fn get", b"fn fetch", 1).replace(b"a.get()", b"a.fetch()"),
        "wrong edit",
    )
    checked = live.check.parse_json(
        tool.invoke(
            tools["compiler"], work, ("editor-buffer", "check"), candidate
        ).decode()
    )
    require(checked["projection"]["status"] == "valid", "invalid preview")
    conflict = subprocess.run(
        [tools["compiler"], *args, "other"],
        input=raw,
        cwd=work,
        capture_output=True,
        timeout=30,
        env={"LC_ALL": "C", "TMPDIR": str(work)},
    )
    require(conflict.returncode == 1 and not conflict.stdout, "unsafe rename")
    return {
        "thera": results,
        "semaprax": [LOCAL_NAMES, preview, checked, conflict.stderr.decode()],
    }


def script(work, disk):
    requests = [
        message(
            "initialize", {"processId": None, "rootUri": None, "capabilities": {}}, 1
        ),
        message("initialized", {}),
    ]

    def change(file, text, version):
        doc = {"uri": (work / file).as_uri(), "version": version}
        if version == 1:
            requests.append(
                message(
                    "textDocument/didOpen",
                    {"textDocument": {**doc, "languageId": "thera", "text": text}},
                )
            )
        else:
            requests.append(
                message(
                    "textDocument/didChange",
                    {"textDocument": doc, "contentChanges": [{"text": text}]},
                )
            )

    def request(file, method, mid, other):
        requests.append(
            message(
                "textDocument/" + method,
                {"textDocument": {"uri": (work / file).as_uri()}, **other},
                mid,
            )
        )

    for v, args in enumerate(["", "1, ", "1, 2, "], 1):
        text = (
            "struct Counter { let n: Int; }\n"
            "impl Counter { pub fn add(self, left: Int, right: Int) -> Int { return self.n + left + right; } }\n"
            "fn main() -> Int {\n    let c = Counter { n: 1 };\n    return c.add("
            + args
            + "\n}\n"
        )
        change("probe.thera", text, v)
        request(
            "probe.thera",
            "signatureHelp",
            v + 1,
            {"position": {"line": 4, "character": len("    return c.add(" + args)}},
        )

    core = "pub fn add(left: Int, right: Int) -> Int { return left + right; }\n"
    app = "import 'core';\nfn main() -> Int { return core.add(1, 2); }\n"
    if disk:
        (work / "core.thera").write_text(core)
        (work / "app.thera").write_text(app)
    change("core.thera", core, 1)
    change("app.thera", app, 1)
    for v, source in enumerate(
        [
            core,
            core.replace("left + right", "left - right"),
            core.replace("fn add", "fn sum"),
            core,
        ],
        1,
    ):
        if v > 1:
            change("core.thera", source, v)
        request("app.thera", "diagnostic", v + 4, {})
    change("names.thera", THERA_NAMES, 1)
    for mid, name in enumerate(("fetch", "other"), 9):
        request(
            "names.thera",
            "rename",
            mid,
            {
                "position": {"line": 5, "character": len("    return a.g")},
                "newName": name,
            },
        )
    requests.extend([message("shutdown", None, 11), message("exit", None)])
    return requests


def language_server(work, tools, disk):
    requests = script(work, disk)
    original = {p.name: read(p, 4096) for p in work.iterdir()}
    result = subprocess.run(
        [tools["runtime"], tools["frontend"], "lsp"],
        input=b"".join(requests),
        capture_output=True,
        timeout=40,
        cwd=work,
        env={"TMPDIR": str(work), "LC_ALL": "C", "PATH": "/usr/bin:/bin"},
    )
    require(
        result.returncode == 0 and not result.stderr and len(result.stdout) < 65536,
        "LSP failure",
    )
    require(
        original == {p.name: read(p, 4096) for p in work.iterdir()},
        "server wrote files",
    )
    for p in original:
        (work / p).unlink()
    raw = result.stdout
    replies = []
    while raw:
        header, raw = raw.split(b"\r\n\r\n", 1)
        n = int(header.removeprefix(b"Content-Length: "))
        require(0 < n <= len(raw), "invalid LSP frame")
        msg = live.check.parse_json(
            raw[:n].decode().replace(work.as_uri(), "file:///fixture")
        )
        raw = raw[n:]
        require(
            msg["jsonrpc"] == "2.0" and msg["id"] == len(replies) + 1,
            "unexpected LSP response",
        )
        replies.append(
            msg["error"] if "error" in msg and msg["id"] == 10 else msg["result"]
        )
    require(len(replies) == 11 and replies[-1] is None, "incomplete LSP conversation")
    for active, reply in zip([0, 1, 1], replies[1:4], strict=True):
        sig = reply["signatures"][0]
        require(
            reply["activeParameter"] == active
            and [p["label"] for p in sig["parameters"]] == ["left: Int", "right: Int"],
            "method slot drift",
        )
    reports = replies[4:8]
    if disk:
        require(
            [len(x["items"]) for x in reports] == [0, 0, 1, 0]
            and "not a public member" in reports[2]["items"][0]["message"],
            "dependent diagnostics drift",
        )
    else:
        require(
            all("cannot resolve import" in x["items"][0]["message"] for x in reports),
            "overlay-only import drift",
        )
    # Strip the machine-specific URI prefix from the request bodies.
    requests = [
        live.check.parse_json(
            x.split(b"\r\n\r\n", 1)[1]
            .decode()
            .replace(work.as_uri(), "file:///fixture")
        )
        for x in requests
    ]
    return {
        "requests": requests,
        "results": replies,
        "files": {k: v.decode() for k, v in original.items()},
    }


def method(work, tools):
    rows = []
    for args in ["", "1, ", "1, 2, "]:
        prefix = (
            'module demo;\n@id("counter") class Counter { @id("counter.n") n: i64, '
            '@id("counter.add") fn add(self: Counter, left: i64, right: i64) -> i64 { self.n + left + right } }\n'
            '@id("app.main") fn main() -> i64 { let c = Counter { n: 1 }; c.add(' + args
        ).encode()
        raw = prefix + b" }\n"
        command = ("editor-buffer", "complete", str(len(prefix)), "4096")
        if len(rows) == 2:
            proc = subprocess.run(
                [tools["compiler"], *command],
                input=raw,
                cwd=work,
                capture_output=True,
                timeout=30,
                env={"LC_ALL": "C", "TMPDIR": str(work)},
            )
            require(
                proc.returncode == 1 and not proc.stdout and b"refused" in proc.stderr,
                "unexpected surplus edit",
            )
            rows.append([raw.decode(), None, proc.stderr.decode()])
            continue
        reply = tool.invoke(tools["compiler"], work, command, raw)
        report = live.check.parse_json(reply.decode())
        item = report["projection"]
        require(
            report["source_sha256"] == c.digest(raw)
            and item["active"] == len(rows)
            and item["target"] == "counter.add"
            and item["receiver"] == "counter"
            and item["start"] == item["end"] == len(prefix)
            and [p["name"] for p in item["parameters"]] == ["left", "right"],
            "bad method signature",
        )
        option = item["options"][0]
        candidate = prefix + option["text"].encode() + raw[len(prefix) :]
        require(c.digest(candidate) == option["candidate_sha256"], "bad insertion")
        checked = tool.invoke(
            tools["compiler"], work, ("editor-buffer", "check"), candidate
        )
        rows.append([raw.decode(), report, live.check.parse_json(checked.decode())])
    return rows


def project(work, tools):
    base = c.ROOT / "examples/calculator-project"
    paths = ["semaprax.toml", "src/core.spx", "src/app.spx", "src/tests.spx"]
    source = {key: read(base / key, 4096) for key in paths}
    (work / "src").mkdir()
    for path, raw in source.items():
        (work / path).write_bytes(raw)

    def check():
        return live.check.parse_json(
            tool.invoke(
                tools["compiler"], work, ("check", "semaprax.toml", "--json")
            ).decode()
        )["revision"]

    rev = check()
    core = source["src/core.spx"].decode()
    variants = {
        "same": core,
        "body": core.replace("left + right", "left - right"),
        "broken": core.replace("calculator.add", "calculator.sum"),
        "restored": core,
    }
    results = {}
    for key, text in variants.items():
        data = {
            "schema": "semaprax.project-overlay.v1",
            "base_revision": rev,
            "overlays": [{"path": "src/core.spx", "source": text}],
        }
        output = tool.invoke(
            tools["compiler"],
            work,
            ("check", "semaprax.toml", "--overlay", "--compare-cold", "--json"),
            encode(data),
            int(key == "broken"),
        )
        report = live.check.parse_json(output.decode())
        require(
            report["base_revision"] == rev and report["cold"]["matched"],
            "cold disagreement",
        )
        if key == "broken":
            require(
                report["status"] == "rejected"
                and report["total"] > 0
                and "revision" not in report,
                "missed invalidation",
            )
        else:
            changed = key == "body"
            require(
                report["status"] == "verified"
                and (report["revision"] != rev) == changed
                and report["work"]["modules_reused"] == 3 - int(changed)
                and report["cold"]["work"]["modules_parsed"] == 3,
                "overlay mismatch",
            )
        results[key] = [data, report]
    require(results["same"] == results["restored"] and check() == rev, "base drift")
    for path, raw in source.items():
        require(read(work / path, 4096) == raw, "project modified")
        (work / path).unlink()
    (work / "src").rmdir()
    return {"sources": {k: c.digest(v) for k, v in source.items()}, "checks": results}


def traces(work, tools, enc):
    # Each step changes one member. The final patch rolls all six back.
    inputs = [[a for a, _ in f.payloads(suffix)] for suffix in ("", "-edited")]
    initial = w.batch_bytes(inputs[0])
    edited = w.batch_bytes(inputs[1])

    def delta(before, after, start):
        i = 0
        while i < min(len(before), len(after)) and before[i] == after[i]:
            i += 1
        j = 0
        while j < min(len(before), len(after)) - i and before[-j - 1] == after[-j - 1]:
            j += 1
        require(i < len(before) or i < len(after), "no change")
        return f"{start + i} {start + len(before) - j} ".encode() + s.frame(
            after[i : len(after) - j]
        )

    operations = []
    states = [initial]
    restore = []
    start = 0
    for i, (before, after) in enumerate(zip(*inputs, strict=True)):
        operations.append(f"edit {i} ".encode() + delta(before, after, start))
        restore.append(delta(after, before, start))
        states.append(w.batch_bytes(inputs[1][: i + 1] + inputs[0][i + 1 :]))
        start += len(after) + len(b"---\n")
    operations.append(b"patch 6 6\n" + b"".join(restore))
    states.append(initial)
    require(states[-2] == edited and len(operations) == 7, "unexpected corpus")
    for raw in states:
        require(
            tool.invoke(tools["compiler"], work, w.CHECK, raw) == b"ok 6\n",
            "cold check",
        )
    out = {}
    for name, args in [("cold", s.SESSION), ("warm", (*s.SESSION, "--incremental"))]:
        requests = [s.frame(initial), *operations]
        replies = [encode(["se1", c.digest(initial)[7:], 6, []])] + [
            f"ok {i} 6\n".encode() for i in range(1, len(states))
        ]
        audit = []
        for i, raw in enumerate(states):
            hits = 5 if name == "warm" and 1 <= i <= 6 else 0
            audit.append(
                (
                    f"stats {i}\nread {i}\n".encode(),
                    f"checked {6 - hits} reused {hits}\n".encode() + s.frame(raw),
                )
            )

        def verify(wire, want):
            actual = tool.invoke(tools["compiler"], work, args, b"".join(wire))
            require(actual == b"".join(want), f"trace drift {name}: {actual[:170]!r}")

        verify(requests, replies)
        wire = [
            part
            for pair in zip(requests, [x for x, _ in audit], strict=True)
            for part in pair
        ]
        want = [
            part
            for pair in zip(replies, [x for _, x in audit], strict=True)
            for part in pair
        ]
        verify(wire, want)
        requests[0] = tool.wire(args, requests[0])
        out[name] = {
            "exchange": s.exchange(enc, requests, replies),
            "observations": [x.split(b"\n", 1)[0].decode() for _, x in audit],
            "audit": s.exchange(enc, [tool.wire(args, wire[0]), *wire[1:]], want),
        }
    out["resend"] = s.exchange(
        enc, [tool.wire(w.CHECK, x) for x in states], [b"ok 6\n"] * len(states)
    )
    return out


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
            "schema": "semaprax.thera.incremental.v1",
            "tools": before,
            "thera_revision": c.THERA,
            "server": language_server(work, tools, True),
            "unsaved": language_server(work, tools, False),
            "methods": method(work, tools),
            "overlay": project(work, tools),
            "traces": traces(work, tools, enc),
        }
        result["rename"] = rename(work, tools, result["server"]["results"])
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
        sys.exit(f"incremental comparison refused: {err}")
