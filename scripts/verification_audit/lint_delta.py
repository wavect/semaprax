#!/usr/bin/env python3
"""Compare checked lint inventories for two explicit source snapshots."""

import argparse
import re
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import matrix as m  # noqa: E402

check, review, regression, require = m.check, m.review, m.regression, m.require


def compare(before, after):
    def inventory(doc):
        require(
            doc["schema"] == "semaprax.lint-review.v1" and doc["authority"] == "none",
            "invalid review",
        )
        functions = doc["functions"]
        ids = [f["id"] for f in functions]
        require(
            all(
                type(f["id"]) is str
                and f["id"]
                and type(f["persistent"]) is bool
                and (
                    f["skipped"] is None
                    or isinstance(f["skipped"], str)
                    and f["skipped"]
                )
                for f in functions
            )
            and len(ids) == len(set(ids))
            and len(ids) <= 1024,
            "invalid function inventory",
        )
        require(
            type(doc["complete"]) is bool
            and doc["complete"]
            == all(f["persistent"] and f["skipped"] is None for f in functions),
            "coverage mismatch",
        )
        require(len(doc["findings"]) <= 256, "finding inventory too large")
        rows = {}
        for finding in doc["findings"]:
            key = (finding["function"], finding["code"], finding["subject"])
            require(
                key[0] in ids
                and all(isinstance(x, str) and x for x in key)
                and re.fullmatch(r"SPX-LINT0(?:0[1-9]|1[0-24-9]|2[01])", key[1]),
                "invalid finding",
            )
            start, end = finding["start"], finding["end"]
            require(
                type(start) is int and type(end) is int and 0 <= start < end <= 1 << 20,
                "invalid span",
            )
            rows.setdefault(key, []).append({"start": start, "end": end})
        for spans in rows.values():
            spans.sort(key=lambda item: (item["start"], item["end"]))
        return {f["id"]: f for f in functions}, rows

    old_functions, old = inventory(before)
    new_functions, new = inventory(after)
    dropped = sorted(set(old_functions) - set(new_functions))
    added_functions = sorted(set(new_functions) - set(old_functions))
    entries = []
    for key in sorted(set(old) | set(new)):
        left, right = old.get(key, []), new.get(key, [])
        retained = min(len(left), len(right)) if key[0] not in dropped else 0
        entries.append(
            dict(
                function=key[0],
                code=key[1],
                subject=key[2],
                before=left,
                after=right,
                retained=retained,
                added=max(0, len(right) - retained),
                removed=0 if key[0] in dropped else max(0, len(left) - retained),
                dropped=len(left) if key[0] in dropped else 0,
            )
        )
    incomplete = (
        not before["complete"]
        or not after["complete"]
        or any(
            not f["persistent"] or f["skipped"] is not None
            for f in before["functions"] + after["functions"]
        )
    )
    counts = {
        name: sum(row[name] for row in entries)
        for name in ("added", "removed", "retained", "dropped")
    }
    return dict(
        entries=entries,
        counts=counts,
        removed_functions=dropped,
        added_functions=added_functions,
        complete=not incomplete,
        passed=not incomplete and not dropped and counts["added"] == 0,
    )


def new_accepted(reports, sources):
    """Outputs that `after` accepts with `@audit` and `before` does not.

    Function, call text, flow and reason identify one acceptance, so a changed
    call or a new flow into an accepted call needs a new decision.
    """

    def rows(doc, source):
        found = []
        for row in doc.get("accepted", []):
            start, end = row["start"], row["end"]
            require(
                type(start) is int
                and type(end) is int
                and 0 <= start < end <= len(source)
                and isinstance(row["function"], str)
                and isinstance(row["reason"], str)
                and (row["subject"] is None or isinstance(row["subject"], str)),
                "invalid accepted output",
            )
            call = source[start:end]
            found.append((row["function"], call, row["subject"], row["reason"]))
        return found

    known = rows(reports[0], sources[0])
    added = []
    for key, row in zip(
        rows(reports[1], sources[1]), reports[1].get("accepted", []), strict=True
    ):
        if key in known:
            known.remove(key)
        else:
            added.append(row)
    return added


def audit(compiler, before, after, scratch):
    require(
        all(p.is_absolute() for p in (compiler, before, after, scratch))
        and scratch.is_dir(),
        "absolute paths required",
    )
    sources = [review.read(p, review.MAX_SOURCE) for p in (before, after)]
    files = {
        "compiler": compiler,
        "driver": Path(__file__).resolve(),
        **{
            mod.__name__: Path(mod.__file__).resolve()
            for mod in (
                m,
                m.b,
                check,
                review,
                regression,
                check.policy,
                check.impact,
                check.run_impacted,
            )
        },
    }

    def pins():
        return {k: regression.file_digest(v) for k, v in files.items()}

    tools = pins()
    reports = []
    with tempfile.TemporaryDirectory(dir=scratch) as dest:
        work = Path(dest)
        for source in sources:
            path = work / "probe.spx"
            path.write_bytes(source)
            status, out, err = check.run_command(
                [compiler, "check", "probe.spx", "--lint", "--review", "--json"],
                work,
                review.MAX_REPORT,
            )
            require(
                status == 0 and not err and out.endswith(b"\n"), "lint review refused"
            )
            doc = check.parse_json(out.decode())
            require(
                doc["source"] == review.digest(source) and path.read_bytes() == source,
                "source binding mismatch",
            )
            require(
                re.fullmatch(r"sha256:[0-9a-f]{64}", doc["revision"])
                and doc["total"] == len(doc["findings"])
                and type(doc["compiler_warnings"]) is int
                and doc["compiler_warnings"] >= 0,
                "invalid review metadata",
            )
            totals = {}
            for item in doc["findings"]:
                require(
                    0 <= item["start"] < item["end"] <= len(source),
                    "range outside source",
                )
                source[item["start"] : item["end"]].decode()
                totals[item["code"]] = totals.get(item["code"], 0) + 1
            require(totals == doc["counts"], "inconsistent finding counts")
            reports.append(doc)
    require(
        [review.read(p, review.MAX_SOURCE) for p in (before, after)] == sources
        and pins() == tools,
        "input drift",
    )
    return dict(
        schema="semaprax.lint-delta.v1",
        authority="none",
        tools=tools,
        before=reports[0],
        after=reports[1],
        accepted_added=new_accepted(reports, sources),
        **compare(*reports),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "before", "after"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--no-new-accepted", action="store_true")
    parser.add_argument("--brief", action="store_true")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        require(
            args.verify is None or args.verify.is_absolute(),
            "absolute receipt required",
        )
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = audit(args.compiler, args.before, args.after, args.scratch)
        raw = review.encode(result)
        require(len(raw) <= review.MAX_REPORT, "report exceeds limit")
        if args.verify:
            require(
                prior == raw == review.read(args.verify, review.MAX_REPORT),
                "receipt mismatch",
            )
        if args.brief:
            raw = review.encode(
                dict(
                    schema="semaprax.lint-delta-brief.v1",
                    authority="none",
                    evidence=review.digest(raw),
                    counts=result["counts"],
                    # An accepted output is no finding, so count it apart.
                    accepted=[
                        len(result[side].get("accepted", []))
                        for side in ("before", "after")
                    ],
                    accepted_added=len(result["accepted_added"]),
                    added_functions=result["added_functions"],
                    compiler_warnings=[
                        result["before"]["compiler_warnings"],
                        result["after"]["compiler_warnings"],
                    ],
                    removed_functions=result["removed_functions"],
                    complete=result["complete"],
                    passed=result["passed"],
                )
            )
        sys.stdout.buffer.write(raw)
        return int(
            args.strict
            and not result["passed"]
            or args.no_new_accepted
            and bool(result["accepted_added"])
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"lint delta refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
