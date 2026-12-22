"""Replay two live editor exchanges, a retained-directory control and lint fixes."""

import argparse
import os
import select
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import repairs as r
from repairs import live, c, w, f, review, tool, encode, require, read, PRIOR

SESSION = ("editor-buffer", "sketch-session", "4096")


def frame(data):
    return str(len(data)).encode() + b"\n" + data


def dialogue(compiler, work, batch, good):
    """Wait for each reply before sending more bytes, including before EOF."""
    p = subprocess.Popen(
        [compiler, *SESSION],
        cwd=work,
        env={"LC_ALL": "C", "TMPDIR": str(work)},
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    deadline = time.monotonic() + 30

    def turn(payload, expected=None):
        require(len(payload) <= 4096, "oversize fixture")
        p.stdin.write(payload)
        p.stdin.flush()
        out = bytearray()
        while len(out) < 4096:
            require(
                select.select([p.stdout], [], [], max(0, deadline - time.monotonic()))[
                    0
                ],
                "session timeout",
            )
            chunk = os.read(p.stdout.fileno(), 4096 - len(out))
            require(chunk, "early EOF")
            out.extend(chunk)
            if expected is not None and len(out) >= len(expected):
                require(out == expected, "reply mismatch")
                return bytes(out)
            if expected is None and b"\n" in out:
                return bytes(out)
        raise ValueError("reply too long")

    try:
        initial = frame(batch)
        raw = turn(initial)
        plan = live.check.parse_json(raw.decode())
        require(encode(plan) == raw and r.apply(batch, plan) == good, "proposal drift")
        accept = f"accept 0 {plan[1]}\n".encode()
        ack = turn(accept, b"ok 1 6\n")
        # Independent audit traffic is kept separate from the repair task.
        audit = []
        for request, reply in [
            (accept, b"stale\n"),
            (f"edit 1 {len(good)} {len(good)} 1\n+".encode(), b"invalid 6\n"),
            (b"read 1\n", frame(good)),
        ]:
            audit.append([request.decode(), turn(request, reply).decode()])
        p.stdin.close()
        require(
            p.wait(timeout=5) == 0 and not p.stderr.read(1) and not p.stdout.read(1),
            "unexpected terminal output",
        )
        return [tool.wire(SESSION, initial), accept], [raw, ack], audit
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()
        for pipe in (p.stdin, p.stdout, p.stderr):
            pipe.close()


def exchange(enc, requests, replies):
    return {
        "requests": [x.decode() for x in requests],
        "replies": [x.decode() for x in replies],
        "costs": f.totals(enc, (requests, replies)),
    }


def phase(work, tools, enc, suffix, previous):
    baseline = r.phase(work, tools, enc, suffix, previous)
    local, foreign = zip(*f.payloads(suffix), strict=True)

    def broken(seq):
        return [f.change(raw, name) for raw, name in zip(seq, c.PAIRS, strict=True)]

    batch = w.batch_bytes(broken(local))
    good = w.batch_bytes(local)
    requests, replies, audit = dialogue(tools["compiler"], work, batch, good)
    require(
        replies[0] == encode(baseline["edits"]["response"]),
        "different opening proposal",
    )
    cmd = b"thera check .\n"
    outputs = [x.encode() for x in previous["thera"]]
    # The pinned live rerun above checks the same filenames in one directory
    # twice. Here grant all six corrections for free and keep both replies.
    other = exchange(enc, [cmd, *broken(foreign), cmd], outputs)
    active = exchange(enc, requests, replies)
    return {
        "session": active,
        "audit": audit,
        "with_audit": f.totals(
            enc,
            (
                requests + [x.encode() for x, _ in audit],
                replies + [x.encode() for _, x in audit],
            ),
        ),
        # A local editor may supply the raw programs without passing them
        # through a model. Count the session approval even in that case.
        "session_preloaded": f.totals(
            enc, ([tool.wire(SESSION), requests[1]], replies)
        ),
        "semaprax_preloaded_free_edits": f.totals(
            enc,
            (
                [tool.wire((*f.REVIEW, "--edits")), tool.wire(w.CHECK)],
                [replies[0], b"ok 6\n"],
            ),
        ),
        "thera_free_edits": other,
        "thera_preloaded_free_edits": f.totals(enc, ([cmd, cmd], outputs)),
        "resend": {
            "semaprax": baseline["edits"]["costs"],
            "thera": previous["costs"]["thera"],
        },
    }


def lint(work, tools):
    path = work / "unused.spx"
    original = b'module lint;\n@id("app.main") fn main() -> i64 {\n    let hint = 42;\n    0\n}\n'
    path.write_bytes(original)
    args = ("check", path.name, "--lint")
    compiler = tools["compiler"]
    severe = tool.invoke(
        compiler, work, (*args, "--fatal-warnings", "--json"), status=1
    )
    require(b"SPX-LINT003" in severe, "warning did not gate")
    raw = tool.invoke(compiler, work, (*args, "--fix-plan", "--json"))
    plan = live.check.parse_json(raw.decode())
    require(
        plan["source"] == c.digest(original) and plan["status"] == "ready",
        "missing safe plan",
    )
    fixed = tool.invoke(compiler, work, (*args, "--fix-preview", plan["source"]))
    require(
        fixed == original.replace(b"let hint", b"let _hint")
        and c.digest(fixed) == plan["candidate"]["source"]
        and read(path, 4096) == original,
        "preview mismatch",
    )
    path.write_bytes(fixed)
    final = tool.invoke(compiler, work, (*args, "--fatal-warnings", "--json"))
    path.unlink()
    path = work / "unused.thera"
    other = b"fn main() -> Int {\n    let hint = 42;\n    return 0;\n}\n"
    path.write_bytes(other)
    observed = []
    for mode in ("--fatal-warnings", "--fix", "--fatal-warnings"):
        rc, out, err = live.invoke(work, tools, "check", mode, path.name)
        require(not err and rc in (0, 1) and len(out) < 4096, "unexpected Thera output")
        observed.append([mode, rc, out.decode(), read(path, 4096).decode()])
    require(
        observed[0][1] == 1
        and "unused-variable" in observed[0][2]
        and observed[0][3] == other.decode()
        and observed[1][1:] == [0, "no fixes available\n", other.decode()]
        and observed[2] == observed[0],
        "warning policy drift",
    )
    path.unlink()
    return {
        "thera": observed,
        "semaprax": {
            "original": original.decode(),
            "strict": severe.decode(),
            "plan": plan,
            "preview": fixed.decode(),
            "rechecked": final.decode(),
        },
    }


def references(work, tools):
    archive = {}
    for key in ("same", "renamed", "missing", "reused"):
        name = "value" if key == "same" else "amount"
        spx = "module guide;\n"
        thera = ""
        if key != "missing":
            spx += f'@id("calc.value") fn {name}() -> i64 {{ 42 }}\n'
            thera += f"fn {name}() -> Int {{ return 42; }}\n"
        if key == "reused":
            spx += '@id("other.value") fn value() -> i64 { 7 }\n'
            thera += "fn value() -> Int { return 7; }\n"
        spx += '\n// See [spx:calc.value]. Example `[spx:absent]`.\n@id("app.main") fn main() -> i64 { 0 }\n'
        thera += (
            "\n/// See [value]. Example `[absent]`.\nfn main() -> Int { return 0; }\n"
        )
        path = work / "guide.spx"
        path.write_text(spx)
        out = tool.invoke(
            tools["compiler"],
            work,
            ("doc", path.name, "--links"),
            status=int(key == "missing"),
        )
        report = live.check.parse_json(out.decode())
        require(
            report["source_digest"] == c.digest(spx.encode())
            and len(report["links"]) == 1
            and read(path, 4096) == spx.encode(),
            "link source drift",
        )
        row = report["links"][0]
        if key == "missing":
            require(
                row["status"] == "unresolved" and row["target"] is None, "dangling link"
            )
        else:
            require(
                row["target"]["id"] == "calc.value" and row["target"]["name"] == name,
                "silent retarget",
            )
        path.unlink()
        path = work / "guide.thera"
        path.write_text(thera)
        status, out, err = live.invoke(
            work, tools, "check", "--fatal-warnings", path.name
        )
        require(
            not err
            and status == int(key in ("renamed", "missing"))
            and out.count(b"(doc-reference)") == status
            and read(path, 4096) == thera.encode(),
            f"doc reference drift: {out[:300]!r}",
        )
        path.unlink()
        archive[key] = {
            "semaprax": [spx, report],
            "thera": [thera, status, out.decode()],
        }
    return archive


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
    prior = live.check.parse_json(read(c.HERE / "feedback.json", 1 << 20).decode())
    enc = c.encoders()
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        pairs = {
            key: phase(work, tools, enc, suffix, prior["phases"][key])
            for key, suffix in (("original", ""), ("edited", "-edited"))
        }
        observed = lint(work, tools)
        links = references(work, tools)
        require(
            not list(work.iterdir()) and pins() == before,
            "unexpected write or tool drift",
        )
    return {
        "schema": "semaprax.thera.sessions.v1",
        "tools": before,
        "phases": pairs,
        "lint": observed,
        "links": links,
    }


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
        sys.exit(f"session comparison refused: {err}")
