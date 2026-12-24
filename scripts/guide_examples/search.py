"""Search and freshly check complete examples embedded in a trusted compiler."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

MAX_GUIDE = 2 * 1024 * 1024
MAX_OUTPUT = 4 * 1024 * 1024
MAX_MATCHES = 32
MAX_SOURCE = 128 * 1024
MARKER = re.compile(r"<!-- expect: (SPX-[A-Z][0-9]{3}) -->\Z")
CURSOR = re.compile(r"(sha256:[0-9a-f]{64}):(0|[1-9][0-9]*)\Z")
CATALOG = (
    ("Floating-point records and precision", "floating-point.spx"),
    ("Unsigned usize arithmetic", "usize-arithmetic.spx"),
    ("Iterator map filter and fold", "iterator-transform.spx"),
)
CATALOG_DIR = Path(__file__).resolve().parent / "examples"


def require(value, message):
    if not value:
        raise ValueError(message)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def encode(value):
    return (
        json.dumps(
            value,
            ensure_ascii=False,
            sort_keys=True,
            separators=(",", ":"),
            allow_nan=False,
        )
        + "\n"
    ).encode()


def file_digest(path):
    require(path.is_absolute() and path.is_file(), "absolute compiler required")
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def invoke(argv, work, limit=MAX_GUIDE):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            argv,
            cwd=work,
            env={"LC_ALL": "C"},
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            timeout=60,
        )
        out.seek(0)
        err.seek(0)
        stdout, stderr = out.read(limit + 1), err.read(65537)
    require(
        len(stdout) <= limit and len(stderr) <= 65536, "compiler output exceeds limit"
    )
    return proc.returncode, stdout, stderr


def extract(data, *, allow_empty=False):
    require(
        len(data) <= MAX_GUIDE and b"\r" not in data and b"\0" not in data,
        "invalid guide bytes",
    )
    text = data.decode("utf-8")
    lines = text.splitlines()
    heading, rows, index = "", [], 0
    while index < len(lines):
        line = lines[index]
        if line.startswith("#") and line.lstrip("#").startswith(" "):
            heading = line.lstrip("#").strip()
        if line.strip() != "```semaprax":
            index += 1
            continue
        start = index + 1
        cursor = index
        while cursor and not lines[cursor - 1].strip():
            cursor -= 1
        marker = lines[cursor - 1].strip() if cursor else ""
        expected = MARKER.fullmatch(marker)
        require(
            not marker.startswith("<!-- expect:") or expected is not None,
            "invalid expectation marker",
        )
        end = start
        while end < len(lines) and lines[end].rstrip() != "```":
            require(
                not lines[end].strip().startswith("```"),
                "nested or malformed example fence",
            )
            end += 1
        require(end < len(lines), "unterminated example fence")
        source = ("\n".join(lines[start:end]) + "\n").encode("utf-8")
        require(0 < len(source) <= MAX_SOURCE and heading, "invalid example")
        rows.append(
            dict(
                ordinal=len(rows),
                heading=heading,
                source=source.decode(),
                source_sha256=digest(source),
                expected=expected.group(1) if expected else None,
            )
        )
        index = end + 1
    require(rows or allow_empty, "no embedded examples")
    return rows


def unique(items):
    result = dict(items)
    require(len(items) == len(result), "duplicate JSON field")
    return result


def checked_example(status, out, err, expected):
    require(not err and out.endswith(b"\n"), "incomplete check result")
    records = [json.loads(line, object_pairs_hook=unique) for line in out.splitlines()]
    require(
        records and all(type(r) is dict for r in records), "invalid diagnostic rows"
    )
    if expected is None:
        footer = records.pop()
        require(
            status == 0
            and set(footer) == {"status", "path", "revision"}
            and footer["status"] == "verified"
            and footer["path"] == "example.spx"
            and re.fullmatch(r"sha256:[0-9a-f]{64}", footer["revision"]),
            "positive check failed",
        )
    else:
        require(status == 1, "negative example accepted")
    errors = []
    for row in records:
        require(
            set(row) - {"related"}
            == {"path", "severity", "code", "location", "message", "help"}
            and row["path"] == "example.spx"
            and row["severity"] in ("error", "warning")
            and type(row["code"]) is str
            and type(row["message"]) is str
            and row["message"],
            "invalid diagnostic",
        )
        if row["severity"] == "error":
            errors.append(row["code"])
    require(
        set(errors) == ({expected} if expected else set()),
        "expected diagnostic mismatch",
    )


def catalog_rows():
    rows = []
    for heading, name in CATALOG:
        path = CATALOG_DIR / name
        require(not path.is_symlink() and path.is_file(), "invalid catalog source")
        with path.open("rb") as source_file:
            data = source_file.read(MAX_SOURCE + 1)
        require(
            0 < len(data) <= MAX_SOURCE
            and b"\r" not in data
            and b"\0" not in data
            and data.endswith(b"\n"),
            "invalid catalog source",
        )
        rows.append(
            dict(
                heading=heading,
                source=data.decode("utf-8"),
                source_sha256=digest(data),
                expected=None,
            )
        )
    return rows


def generate(
    compiler,
    query,
    mode,
    scratch,
    *,
    run=invoke,
    catalog=False,
    allow_empty_guide=False,
):
    require(
        type(query) is str
        and 0 < len(query.encode()) <= 128
        and "\n" not in query
        and "\r" not in query,
        "invalid query",
    )
    require(mode in ("positive", "diagnostic"), "invalid mode")
    require(
        scratch.is_absolute() and scratch.is_dir(),
        "absolute scratch directory required",
    )
    binary = file_digest(compiler)
    with tempfile.TemporaryDirectory(prefix="guide-examples-", dir=scratch) as name:
        work = Path(name)
        status, guide, err = run([str(compiler), "help", "language", "all"], work)
        require(status == 0 and not err, "compiler guide unavailable")
        rows = extract(guide, allow_empty=allow_empty_guide)
        supplement = catalog_rows() if catalog else []
        for row in supplement:
            rows.append(dict(ordinal=len(rows), **row))
        catalog_hash = digest(encode(supplement)) if catalog else None
        selected = [
            row
            for row in rows
            if (row["expected"] is None) == (mode == "positive")
            and query.casefold() in (row["heading"] + "\n" + row["source"]).casefold()
        ]
        require(
            len(selected) <= MAX_MATCHES, "too many matching examples; narrow query"
        )
        for row in selected:
            source = row["source"].encode()
            (work / "example.spx").write_bytes(source)
            status, out, err = run(
                [str(compiler), "check", "example.spx", "--json"], work, 65536
            )
            checked_example(status, out, err, row["expected"])
            if mode == "positive":
                fmt, fmt_out, fmt_err = run(
                    [str(compiler), "fmt", "example.spx", "--check"], work, 65536
                )
                require(
                    fmt == 0 and not fmt_err and not fmt_out, "example is not canonical"
                )
            require((work / "example.spx").read_bytes() == source, "example drift")
        second, repeat, repeat_err = run(
            [str(compiler), "help", "language", "all"], work
        )
        require(
            second == 0
            and not repeat_err
            and repeat == guide
            and file_digest(compiler) == binary
            and (not catalog or digest(encode(catalog_rows())) == catalog_hash),
            "compiler, guide or catalog drift",
        )
    doc = dict(
        schema="semaprax.guide-examples.v1",
        authority="none",
        compiler=binary,
        guide=digest(guide),
        query=query,
        mode=mode,
        total=len(selected),
        rows=selected,
    )
    if catalog:
        doc["catalog"] = catalog_hash
    wire = encode(doc)
    require(len(wire) <= MAX_OUTPUT, "example report exceeds limit")
    return wire


def page(full, after, budget):
    require(type(budget) is int and 1 <= budget <= MAX_OUTPUT, "invalid byte budget")
    document = json.loads(full)
    identity = digest(full)
    if after is None:
        offset = 0
    else:
        match = CURSOR.fullmatch(after)
        require(
            match is not None and match[1] == identity, "invalid or stale continuation"
        )
        offset = int(match[2])
    rows = document["rows"]
    require((after is None or 0 < offset < len(rows)), "continuation outside results")

    def render(end):
        result = dict(
            schema="semaprax.guide-example-page.v1",
            authority="none",
            receipt=identity,
            compiler=document["compiler"],
            guide=document["guide"],
            query=document["query"],
            mode=document["mode"],
            total=len(rows),
            offset=offset,
            next=(identity + ":" + str(end)) if end < len(rows) else None,
            rows=rows[offset:end],
        )
        if "catalog" in document:
            result["catalog"] = document["catalog"]
        return encode(result)

    end = offset
    require(len(render(end)) <= budget, "budget cannot hold page header")
    while end < len(rows):
        candidate = render(end + 1)
        if len(candidate) > budget:
            break
        end += 1
    require(
        end > offset or offset == len(rows), "budget cannot hold next complete example"
    )
    return render(end)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--query", required=True)
    parser.add_argument(
        "--catalog",
        action="store_true",
        help="include the trusted local runnable supplement",
    )
    parser.add_argument(
        "--mode", choices=("positive", "diagnostic"), default="positive"
    )
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--after")
    parser.add_argument("--max-bytes", type=int, default=8192)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        require(
            not args.full or args.after is None, "full report cannot use a continuation"
        )
        if args.verify:
            require(
                args.verify.is_file() and args.verify.stat().st_size <= MAX_OUTPUT,
                "invalid receipt",
            )
            prior = args.verify.read_bytes()
        else:
            prior = None
        full = generate(
            args.compiler, args.query, args.mode, args.scratch, catalog=args.catalog
        )
        require(prior is None or prior == full, "stale or different receipt")
        sys.stdout.buffer.write(
            full if args.full else page(full, args.after, args.max_bytes)
        )
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"guide examples refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
