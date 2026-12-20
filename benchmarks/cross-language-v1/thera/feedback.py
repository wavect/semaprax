"""Replay paired mistakes, corrections and focused opt-in lint on local fixtures."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import workflows as w
from workflows import c, live, review, tool, encode, require, read

REVIEW = ("editor-buffer", "sketch-review", "4096")
BRIEF = (*REVIEW, "--brief")
PROBES = {
    "discard": ("1 + 2; ", "0", ["SPX-LINT001"]),
    "read": ("let _hint = 42; ", "_hint", ["SPX-LINT002"]),
    "intentional": ("let _hint = 42; ", "0", []),
    "unused": ("let hint = 42; ", "0", ["SPX-LINT003"]),
    "returned": ("", "1 + 2", []),
}


def change(source, name):
    target = name.encode() + b"("
    start = source.rindex(target)
    return source[:start] + target[:-2] + b"z(" + source[start + len(target) :]


def payloads(suffix):
    pairs = {k: p for k, _, p in live.sources() if "thera" in p}
    return [w.sketch(pairs[k + suffix]) for k in c.PAIRS]


def totals(enc, attempts):
    return w.exchange(
        [c.measure(data, enc) for data in attempts[0]],
        [c.measure(data, enc) for data in attempts[1]],
    )


def repair(work, tools, enc, suffix):
    pairs = payloads(suffix)
    files = [work / f"{key}.thera" for key in c.PAIRS]
    clean, controls = map(list, zip(*pairs, strict=True))
    broken = [change(raw, name) for raw, name in zip(clean, c.PAIRS, strict=True)]
    foreign = [change(raw, name) for raw, name in zip(controls, c.PAIRS, strict=True)]
    batch = w.batch_bytes(broken)
    fixed = w.batch_bytes(clean)
    spx = tools["compiler"]
    raw = tool.invoke(spx, work, REVIEW, batch, 1)
    report = live.check.parse_json(raw.decode())
    require(
        report["source_sha256"] == c.digest(batch)
        and report["operation"] == "sketch-review"
        and report["projection"]["members"] == 6,
        "unbound review",
    )
    errors = report["projection"]["failures"]
    require(len(errors) == 6, "partial review")
    restored = batch
    lines = []
    for n, (error, name) in enumerate(zip(errors, c.PAIRS, strict=True), 1):
        a, b = error["range"]
        typed = name[:-1] + "z"
        hint = f"did you mean `{name}`?"
        require(
            error["member"] == n
            and error["code"] == "SPX-T203"
            and error["help"] == hint
            and batch[a:b].startswith(typed.encode() + b"(")
            and batch[a:b].endswith(b")"),
            f"wrong local advice {name}: {error}",
        )
        restored = restored[:a] + name.encode() + restored[a + len(name) :]
        lines.append(f"{n}@{a}..{b} SPX-T203 {hint}\n")
    require(restored == fixed, "mapped edits did not recover exact input")
    brief = tool.invoke(spx, work, BRIEF, batch, 1)
    require(brief == "".join(lines).encode(), "brief response drift")
    success = tool.invoke(spx, work, w.CHECK, restored)
    require(success == b"ok 6\n", "recheck failed")
    replies = []
    for index, data in enumerate((foreign, controls)):
        for path, source in zip(files, data, strict=True):
            path.write_bytes(source)
        status, out, err = live.invoke(work, tools, "check", ".")
        require(
            status == 1 - index
            and not err
            and len(out) < 4096
            and all(
                read(path, 4096) == source
                for path, source in zip(files, data, strict=True)
            ),
            "wrong Thera status, stderr or write",
        )
        if not index:
            require(
                out.endswith(b"Checked 6 source files; 6 issues found.\n")
                and all(
                    f"{name}.thera:".encode() in out
                    and f"undefined name: {name[:-1]}z".encode() in out
                    for name in c.PAIRS
                ),
                f"review Thera diagnostics {out[:450]!r}",
            )
        else:
            require(
                out == b"Checked 6 source files; 0 issues found.\n",
                "Thera recovery failed",
            )
        replies.append(out)
    for path in files:
        path.unlink()
    costs = {}
    for mode, args, reply in [("structured", REVIEW, raw), ("brief", BRIEF, brief)]:
        costs[mode] = totals(
            enc, ([tool.wire(args, batch), tool.wire(w.CHECK, fixed)], [reply, success])
        )
    cmd = b"thera check .\n"
    costs["thera"] = totals(enc, ([cmd, *foreign, cmd, *controls], replies))
    return {
        "costs": costs,
        "review": report,
        "brief": brief.decode(),
        "thera": [x.decode() for x in replies],
    }


def lint(work, tools):
    results = {}
    for key, (prefix, tail, expected) in PROBES.items():
        local = (
            'module lint;\n@id("app.main") fn main() -> i64 { ' + prefix + tail + " }\n"
        ).encode()
        other = ("fn main() -> Int { " + prefix + "return " + tail + "; }\n").encode()
        path = work / "probe.spx"
        path.write_bytes(local)
        out = tool.invoke(
            tools["compiler"], work, ("check", path.name, "--lint", "--json")
        )
        rows = [live.check.parse_json(line) for line in out.decode().splitlines()]
        summary = rows.pop()
        require(
            read(path, 4096) == local
            and summary["status"] == "verified"
            and summary["lint"]
            == {
                "schema": "semaprax.lint.v1",
                "shown": len(expected),
                "total": len(expected),
                "omitted": 0,
            }
            and [r["code"] for r in rows if r["code"].startswith("SPX-LINT")]
            == expected,
            f"unexpected lint for {key}: {out[:450]!r}",
        )
        path.unlink()
        path = work / "probe.thera"
        path.write_bytes(other)
        observed = {}
        for command in ("check", "lint"):
            status, out, err = live.invoke(work, tools, command, path.name)
            require(
                status == 0
                and not err
                and len(out) < 4096
                and read(path, 4096) == other,
                "Thera lint drift",
            )
            if command == "check":
                require(
                    (b"unused-variable" in out) == (key == "unused")
                    and (
                        key == "unused"
                        or out == b"Checked 1 source file; 0 issues found.\n"
                    ),
                    f"check drift: {key}",
                )
            else:
                require(out == b"0 suggestion(s)\n", "lint drift")
            observed[command] = out.decode()
        path.unlink()
        results[key] = {
            "semaprax": rows,
            "thera": observed,
            "inputs": [c.digest(x) for x in (local, other)],
        }
    return results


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
        drivers = live.local_pins() | {
            str(p.relative_to(c.ROOT)): review._file_digest(p)
            for p in (
                Path(__file__),
                Path(w.__file__),
                Path(w.compact.__file__),
                Path(tool.__file__),
                c.HERE / "drafts.py",
            )
        }
        return {k: review._file_digest(p) for k, p in tools.items()} | {
            "sdk": live.SDK,
            "drivers": drivers,
        }

    before = pins()
    enc = c.encoders()
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        pairs = {
            key: repair(work, tools, enc, suffix)
            for key, suffix in (("original", ""), ("edited", "-edited"))
        }
        warnings = lint(work, tools)
        require(
            not list(work.iterdir()) and pins() == before,
            "unexpected write or tool drift",
        )
    return {
        "schema": "semaprax.thera.feedback.v1",
        "tools": before,
        "phases": pairs,
        "lint": warnings,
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
        sys.exit(f"feedback comparison refused: {err}")
