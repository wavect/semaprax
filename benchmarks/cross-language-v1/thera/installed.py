"""Replay the installed creation, library and unknown-call workflows locally."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare as live
import corpus as c
from compare import encode, read, require, digest, review, check
from drafts import draft

CREATE = ("editor-buffer", "create", "4096")
LOOKUPS = {
    "strings+has": ["std.text.contains"],
    "file+read": ["std.fs.read"],
    "vector+push": ["std.collections.vec.push"],
    "get": ["std.collections.vec.get", "std.mem.box.get", "std.bytes.get_or"],
    "json+decoded_token_eq": [
        "std.data.json.dec.decoded_token_eq",
        "std.data.json.query.decoded_token_eq",
    ],
    "Map.has": [],
}
UNITS = ("bytes", *c.VOCAB)
BASELINE = "sha256:9f30da1a2474d49f368435eca889a0d04e4432193b16cfd4d9b54371808140cf"


def invoke(spx, work, args, stdin=b"", status=0):
    p = subprocess.run(
        [spx, *args],
        input=stdin,
        cwd=work,
        capture_output=True,
        timeout=60,
        env={"LC_ALL": "C", "TMPDIR": str(work)},
    )
    require(
        p.returncode == status and not p.stderr and 0 < len(p.stdout) <= 1 << 20,
        f"unexpected result for {args} ({p.returncode}) {p.stderr[:120]!r}",
    )
    return p.stdout


def wire(args, stdin=b""):
    # Model-visible text, including one LF after the command. No shell quoting
    # or paths other than the literal probe filename are needed by these cases.
    return ("semaprax " + " ".join(args) + "\n").encode() + stdin


def cost(enc, args, reply, stdin=b""):
    return {
        "request": c.measure(wire(args, stdin), enc),
        "reply": c.measure(reply, enc),
    }


def parse_page(data, expected):
    require(data.endswith(b"\n") and len(data) <= 1024, "page length")
    require(
        data.decode().splitlines()
        == [f"matches {len(expected)} start 0", *expected, "complete"],
        "unexpected library IDs or incomplete page",
    )


def lookup(spx, work, enc):
    rows = {}
    for query, ids in LOOKUPS.items():
        args = ("help", "library", f"find:{query}:0")
        data = invoke(spx, work, args)
        parse_page(data, ids)
        cards = {}
        for key in ids:
            exact = ("help", "library", key)
            out = invoke(spx, work, exact)
            require(
                out.startswith((key + "\ndependency ").encode())
                and b"\nprofile " in out,
                "wrong card",
            )
            cards[key] = cost(enc, exact, out)
        rows[query] = {"discovery": cost(enc, args, data), "cards": cards}
    return rows


def diagnostics(spx, work, enc):
    out = {}
    path = work / "probe.spx"
    args = ("check", "probe.spx", "--json")
    for key in ("index_of", "read_u16_xe", "canonicaliz", "local"):
        name = "canonicaliz" if key == "local" else key
        decl = (
            '@id("app.local") fn canonicalizz(x:i64)->i64{x}\n'
            if key == "local"
            else ""
        )
        raw = (
            f'module probe;\n{decl}@id("app.main") fn main()->i64{{{name}(1)}}\n'
        ).encode()
        path.write_bytes(raw)
        reply = invoke(spx, work, args, status=1)
        result = check.check_output(1, reply, b"", raw)
        require(result["errors"] == 1, "unexpected diagnostic count")
        error = next(d for d in result["diagnostics"] if d["severity"] == "error")
        hint = error["help"]
        require(
            error["code"] == "SPX-T203" and path.read_bytes() == raw,
            "unexpected diagnostic",
        )
        row = out[key] = {
            "source": c.measure(raw, enc),
            "check": cost(enc, args, reply),
            "hint": hint,
        }
        if key == "index_of":
            require(
                all(
                    x in hint
                    for x in (
                        "std.bytes.index_of",
                        "std.env.index-of",
                        "semaprax help library index_of",
                    )
                ),
                "missing library owners",
            )
        elif key == "read_u16_xe":
            require(
                "did you mean" not in hint and "std." not in hint, "ambiguous spelling"
            )
        elif key == "canonicaliz":
            require(
                "semaprax help library std.int.decimal.canonicalize" in hint,
                "missing unique library suggestion",
            )
        else:
            require(hint == "did you mean `canonicalizz`?", "lost local precedence")
            fixed = raw.replace(b"canonicaliz(1)", b"canonicalizz(1)")
            path.write_bytes(fixed)
            success = invoke(spx, work, args)
            require(
                check.check_output(0, success, b"", fixed)["status"] == "accepted"
                and path.read_bytes() == fixed,
                "local repair failed",
            )
            row["repair"] = {
                "source": c.measure(fixed, enc),
                "check": cost(enc, args, success),
            }
    path.unlink()
    return out


def totals(cases):
    return {
        phase: {
            field: {
                unit: sum(cases[k + suffix][field][unit] for k in c.PAIRS)
                for unit in UNITS
            }
            for field in ("draft", "request", "reply", "thera")
        }
        for phase, suffix in [("original", ""), ("edited", "-edited")]
    }


def modules(spx, work, enc):
    reference = read(c.HERE / "observed.json", 1 << 20)
    require(digest(reference) == BASELINE, "changed first study")
    prior = check.parse_json(reference.decode())["cases"]
    rows = {}
    for key, _, pair in live.sources():
        if "thera" not in pair:
            continue
        raw = draft(pair["spx"])
        result = invoke(spx, work, CREATE, raw)
        require(
            result == pair["spx"] and not list(work.iterdir()),
            "wrong canonical bytes or unexpected writes",
        )
        row = cost(enc, CREATE, result, raw)
        row.update(draft=c.measure(raw, enc), thera=c.measure(pair["thera"], enc))
        require(
            {"spx": row["reply"], "thera": row["thera"]} == prior[key]["source"],
            "canonical source drift",
        )
        rows[key] = row
    return rows


def run(spx, scratch):
    require(
        spx.is_absolute() and scratch.is_absolute() and scratch.is_dir(),
        "absolute paths required",
    )

    def pins():
        return {
            "compiler": review._file_digest(spx),
            "prior": BASELINE,
            "drivers": live.local_pins()
            | {
                str(p.relative_to(c.ROOT)): review._file_digest(p)
                for p in (Path(__file__), c.HERE / "drafts.py")
            },
        }

    tools = pins()
    enc = c.encoders()
    with tempfile.TemporaryDirectory(dir=scratch) as dest:
        work = Path(dest)
        cases = modules(spx, work, enc)
        library = lookup(spx, work, enc)
        errors = diagnostics(spx, work, enc)
        require(not list(work.iterdir()) and tools == pins(), "workspace or tool drift")
    return {
        "schema": "semaprax.thera.installed.v1",
        "tools": tools,
        "cases": cases,
        "totals": totals(cases),
        "library": library,
        "diagnostics": errors,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        report = encode(run(args.compiler, args.scratch))
        if args.verify:
            require(read(args.verify, 1 << 20) == report, "receipt drift")
        sys.stdout.buffer.write(report)
    except (
        ValueError,
        TypeError,
        OSError,
        KeyError,
        IndexError,
        subprocess.SubprocessError,
    ) as err:
        sys.exit(f"installed study refused: {err}")
