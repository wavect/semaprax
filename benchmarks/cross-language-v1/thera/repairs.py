"""Replay compact diagnostic and verified proposal costs and check documented values."""

import argparse
import sys
import subprocess
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import feedback as f
from feedback import live, c, w, review, tool, encode, require, read

PRIOR = "sha256:493a138fc93e9d3de077a2fd27dbc0acf1c3d501909e923f230e9454776f13f5"


def apply(batch, proposal):
    tag, digest, count, edits = proposal
    require(
        tag == "se1"
        and c.digest(batch) == "sha256:" + digest
        and count == len(c.PAIRS),
        "stale or unexpected plan",
    )
    require(len(edits) == count, "partial repair")
    result = []
    cursor = 0
    for i, (row, name) in enumerate(zip(edits, c.PAIRS, strict=True), 1):
        n, a, b, new = row
        require(
            n == i
            and cursor <= a < b <= len(batch)
            and batch[a:b] == (name[:-1] + "z").encode()
            and new == name,
            "wrong edit",
        )
        result.extend((batch[cursor:a], new.encode()))
        cursor = b
    return b"".join(result) + batch[cursor:]


def phase(work, tools, enc, suffix, previous):
    before = f.repair(work, tools, enc, suffix)
    require(before == previous, "baseline replies or charges changed")
    clean = [local for local, _ in f.payloads(suffix)]
    broken = w.batch_bytes(
        [f.change(raw, name) for raw, name in zip(clean, c.PAIRS, strict=True)]
    )
    good = w.batch_bytes(clean)
    result = {}
    for mode, tag in (("compact", "sr1"), ("edits", "se1")):
        args = (*f.REVIEW, "--" + mode)
        raw = tool.invoke(tools["compiler"], work, args, broken, 1)
        data = live.check.parse_json(raw.decode())
        require(
            encode(data) == raw and data[:3] == [tag, c.digest(broken)[7:], len(clean)],
            "unbound response",
        )
        if mode == "compact":
            fixes = []
            for e in before["review"]["projection"]["failures"]:
                fixes.append([e["member"], *e["range"], e["code"], e["help"]])
            require(data[3] == fixes, "lost error information")
            restored = good
        else:
            restored = apply(broken, data)
            require(restored == good, "incorrect repair")
        success = tool.invoke(tools["compiler"], work, w.CHECK, restored)
        require(success == b"ok 6\n", "recheck failed")
        clear = tool.invoke(tools["compiler"], work, args, good)
        require(
            live.check.parse_json(clear.decode()) == [tag, c.digest(good)[7:], 6, []],
            "invalid success",
        )
        result[mode] = {
            "response": data,
            "costs": f.totals(
                enc,
                (
                    [tool.wire(args, broken), tool.wire(w.CHECK, restored)],
                    [raw, success],
                ),
            ),
        }
    return result


DOCS = {
    "correct": ("6 * 7", 42),
    "stale": ("6 * 7", 43),
    "undefined": ("missing(7)", 42),
}


def material(expr, value):
    local = (
        f"<!-- returns: {value} -->\n```semaprax\nmodule demo;\n\n"
        '@id("app.main")\nfn main() -> i64\n{\n    ' + expr + "\n}\n```\n"
    ).encode()
    other = (
        f"/// Example.\n///\n/// ```thera\n/// {expr} // => {value}\n/// ```\n"
        "fn main() -> Int { return 0; }\n"
    ).encode()
    return local, other


def docs(work, tools):
    result = {}
    for name, pair in DOCS.items():
        local, other = material(*pair)
        path = work / "guide.thera"
        path.write_bytes(other)
        rc, out, err = live.invoke(work, tools, "check", "--fatal-warnings", path.name)
        require(
            not err and read(path, 4096) == other and rc == int(name == "undefined"),
            "foreign guide failed",
        )
        if name == "undefined":
            require(
                b"undefined name: missing (doc-example)" in out,
                "missed invalid example",
            )
        else:
            require(
                out == b"Checked 1 source file; 0 issues found.\n",
                "unexpected Thera output",
            )
        path.unlink()
        path = work / "guide.md"
        path.write_bytes(local)
        answer = tool.invoke(
            tools["compiler"],
            work,
            ("check", path.name, "--examples", "--run", "--json"),
            status=int(name != "correct"),
        )
        report = live.check.parse_json(answer.decode())
        require(
            read(path, 4096) == local
            and report["guide"] == c.digest(local)
            and report["total"] == 1,
            "wrong guide",
        )
        row = report["examples"][0]
        require(
            row["line"] == 2
            and row["result"] == ("passed" if name == "correct" else "failed"),
            "wrong guide status",
        )
        if name == "undefined":
            require(
                "SPX-T203" in row["actual"].get("codes", []),
                "missing call was not rejected",
            )
        else:
            require(
                row["actual"]["value"] == "42"
                and row["expected"]["value"] == str(pair[1]),
                "wrong example value",
            )
        path.unlink()
        result[name] = {
            "inputs": [c.digest(x) for x in (local, other)],
            "thera": {"exit": rc, "stdout": out.decode()},
            "semaprax": report,
        }
    return result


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
        observed = docs(work, tools)
        require(
            not list(work.iterdir()) and pins() == before,
            "unexpected write or tool drift",
        )
    return {
        "schema": "semaprax.thera.repairs.v1",
        "tools": before,
        "phases": pairs,
        "examples": observed,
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
        sys.exit(f"repair comparison refused: {err}")
