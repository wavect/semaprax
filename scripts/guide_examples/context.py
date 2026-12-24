"""Fresh compiler-bound diagnostic lessons and complete guide sections."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import search  # noqa: E402

CODE = re.compile(r"SPX-[A-Z][0-9]{3}\Z")
HEADING = re.compile(r"^(#{1,6}) (.+?)\s*$")


def section(data, title):
    text = data.decode("utf-8")
    lines = text.splitlines(keepends=True)
    headings = []
    in_fence = False
    for i, line in enumerate(lines):
        if line.strip().startswith("```"):
            in_fence = not in_fence
            continue
        match = HEADING.fullmatch(line.rstrip("\n")) if not in_fence else None
        if match:
            headings.append((i, len(match[1]), match[2]))
    search.require(not in_fence, "unterminated guide fence")
    matches = [(i, level) for i, level, name in headings if name == title]
    search.require(len(matches) == 1, "missing or ambiguous section heading")
    start, level = matches[0]
    end = next((i for i, n, _ in headings if i > start and n <= level), len(lines))
    return "".join(lines[start:end]).encode()


def check_rows(rows, compiler, work, run):
    search.require(len(rows) <= search.MAX_MATCHES, "too many examples")
    for row in rows:
        source = row["source"].encode()
        path = work / "example.spx"
        path.write_bytes(source)
        status, out, err = run(
            [str(compiler), "check", "example.spx", "--json"], work, 65536
        )
        search.checked_example(status, out, err, row["expected"])
        if row["expected"] is None:
            status, out, err = run(
                [str(compiler), "fmt", "example.spx", "--check"], work, 65536
            )
            search.require(
                status == 0 and not out and not err, "example is not canonical"
            )
        search.require(path.read_bytes() == source, "example drift")


def read_source(path):
    search.require(
        path.is_absolute() and not path.is_symlink() and path.is_file(),
        "invalid source path",
    )
    with path.open("rb") as stream:
        data = stream.read(search.MAX_SOURCE + 1)
    search.require(0 < len(data) <= search.MAX_SOURCE, "invalid source size")
    return data


def related_rules(guide, code):
    """Keep guide alternatives separate from actual compiler advice."""
    title = "Habits from other languages: diagnostic index"
    if title.encode() not in guide:
        return []
    rules = []
    fenced = False
    for line in section(guide, title).decode().splitlines():
        if line.strip().startswith("```"):
            fenced = not fenced
            continue
        if fenced or not line.startswith("|") or not line.endswith("|"):
            continue
        cells = [part.strip() for part in line[1:-1].split("|")]
        if len(cells) != 3:
            continue
        example, codes, fix = cells
        choices = [item.strip().strip("`") for item in codes.split(",")]
        if code in choices and example and fix:
            rules.append({"example": example, "guidance": fix})
    return rules


def diagnostic_codes(status, out, err):
    search.require(
        status == 1 and not err and out.endswith(b"\n"),
        "source check refused or has no error",
    )
    records = [
        json.loads(line, object_pairs_hook=search.unique) for line in out.splitlines()
    ]
    codes = {}
    seen = set()
    for row in records:
        search.require(
            type(row) is dict
            and set(row) - {"related"}
            == {"path", "severity", "code", "location", "message", "help"}
            and row["path"] == "example.spx"
            and row["severity"] in ("error", "warning")
            and type(row["code"]) is str
            and CODE.fullmatch(row["code"])
            and type(row["message"]) is str
            and bool(row["message"])
            and (row["help"] is None or type(row["help"]) is str),
            "invalid source diagnostic",
        )
        identity = search.encode(row)
        search.require(identity not in seen, "duplicate source diagnostic")
        seen.add(identity)
        if row["severity"] == "error":
            codes.setdefault(row["code"], []).append(
                {"message": row["message"], "help": row["help"]}
            )
    return codes


def generate(
    compiler,
    scratch,
    *,
    title=None,
    source=None,
    code=None,
    compact=False,
    run=search.invoke,
):
    search.require(
        scratch.is_absolute() and scratch.is_dir(), "absolute scratch required"
    )
    search.require(
        (title is not None) != (source is not None), "choose section or diagnostic"
    )
    search.require(not compact or title is not None, "compact requires section")
    search.require(
        title is None or (0 < len(title.encode()) <= 256 and "\n" not in title),
        "invalid title",
    )
    search.require(
        source is None or (type(code) is str and CODE.fullmatch(code)),
        "invalid diagnostic code",
    )
    binary = search.file_digest(compiler)
    held = read_source(source) if source is not None else None
    with tempfile.TemporaryDirectory(prefix="guide-context-", dir=scratch) as name:
        work = Path(name)
        status, guide, err = run([str(compiler), "help", "language", "all"], work)
        search.require(status == 0 and not err, "compiler guide unavailable")
        all_rows = search.extract(guide)
        if source is not None:
            target = work / "example.spx"
            target.write_bytes(held)
            status, out, err = run(
                [str(compiler), "check", "example.spx", "--json"], work, 65536
            )
            matching = diagnostic_codes(status, out, err)
            search.require(
                code in matching,
                "requested error not present",
            )
            search.require(target.read_bytes() == held, "source copy drift")
            negatives = [r for r in all_rows if r["expected"] == code]
            search.require(negatives, "no checked lesson for diagnostic")
            headings = {r["heading"] for r in negatives}
            search.require(len(headings) == 1, "ambiguous diagnostic lesson headings")
            section(
                guide, next(iter(headings))
            )  # reject repeated identical headings too
            rows = [
                r
                for r in all_rows
                if r in negatives
                or (r["expected"] is None and r["heading"] in headings)
            ]
            body = dict(
                mode="diagnostic",
                code=code,
                diagnostics=matching[code],
                related_rules=related_rules(guide, code),
                source_sha256=search.digest(held),
                rows=rows,
            )
        else:
            content = section(guide, title)
            rows = search.extract(content) if b"```semaprax" in content else []
            body = dict(
                mode="section", heading=title, section=content.decode(), rows=rows
            )
        check_rows(rows, compiler, work, run)
        status, again, err = run([str(compiler), "help", "language", "all"], work)
        search.require(
            status == 0
            and not err
            and again == guide
            and search.file_digest(compiler) == binary
            and (source is None or read_source(source) == held),
            "compiler, guide or source drift",
        )
    doc = dict(
        schema="semaprax.guide-context.v1",
        authority="none",
        compiler=binary,
        guide=search.digest(guide),
        nonclaims=[
            "narrative_not_semantically_verified",
            "examples_are_not_source_repairs",
        ],
        **body,
    )
    if compact:
        doc["schema"] = "semaprax.guide-context-compact.v1"
        doc["rows"] = [
            {key: value for key, value in row.items() if key != "source"}
            for row in rows
        ]
    wire = search.encode(doc)
    search.require(len(wire) <= search.MAX_OUTPUT, "context exceeds limit")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument("--section")
    choice.add_argument("--source", type=Path)
    parser.add_argument("--code")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--max-bytes", type=int, default=8192)
    args = parser.parse_args()
    try:
        search.require(
            (args.source is not None) == (args.code is not None), "code requires source"
        )
        search.require(1 <= args.max_bytes <= search.MAX_OUTPUT, "invalid byte budget")
        wire = generate(
            args.compiler,
            args.scratch,
            title=args.section,
            source=args.source,
            code=args.code,
            compact=args.compact,
        )
        if args.verify:
            search.require(
                args.verify.is_file()
                and args.verify.stat().st_size <= search.MAX_OUTPUT
                and args.verify.read_bytes() == wire,
                "stale or different receipt",
            )
        search.require(
            len(wire) <= args.max_bytes, "budget cannot hold complete context"
        )
        sys.stdout.buffer.write(wire)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"guide context refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
