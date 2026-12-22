"""Check the direct examples as individual programs, without executing them."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import corpus as c
from compare import encode, read, require, review, check


def examples():
    # Project subtrees have their own manifests. A single-file scan is invalid there.
    return sorted((c.ROOT / "examples").glob("*.spx"))


def run(compiler, scratch):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute paths required",
    )
    files = examples()
    require(
        bool(files) and all(f.is_file() and not f.is_symlink() for f in files),
        "no direct standalone examples or untrusted path",
    )
    digest = review._file_digest(compiler)
    results = {}
    with tempfile.TemporaryDirectory(dir=scratch) as dest:
        work = Path(dest)
        for f in files:
            raw = read(f, 1 << 20)
            path = work / f.name
            path.write_bytes(raw)
            status, out, err = check.run_command(
                [compiler, "check", f.name, "--lint", "--json"],
                work,
                env={"LC_ALL": "C", "TMPDIR": str(work)},
            )
            require(
                status in (0, 1)
                and not err
                and out.endswith(b"\n")
                and read(path, 1 << 20) == raw
                and read(f, 1 << 20) == raw,
                "bad lint invocation",
            )
            rows = [check.parse_json(line) for line in out.decode().splitlines()]
            if status == 0:
                summary = rows.pop()
                require(
                    summary["status"] == "verified"
                    and summary["lint"]["omitted"] == 0
                    and summary["lint"]["total"]
                    == sum(r["code"].startswith("SPX-LINT") for r in rows),
                    "incomplete lint output",
                )
            else:
                require(
                    any(r.get("severity") == "error" for r in rows)
                    and not any(r.get("code", "").startswith("SPX-LINT") for r in rows),
                    "wrong failure",
                )
            results[f.name] = {
                "source": c.digest(raw),
                "exit": status,
                "diagnostics": rows,
            }
            path.unlink()
        require(
            files == examples()
            and not list(work.iterdir())
            and review._file_digest(compiler) == digest,
            "unexpected drift",
        )
    return {
        "schema": "semaprax.thera.lint-examples.v1",
        "compiler": digest,
        "driver": review._file_digest(Path(__file__)),
        "results": results,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        report = encode(run(args.compiler, args.scratch))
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
        sys.exit(f"example lint refused: {err}")
