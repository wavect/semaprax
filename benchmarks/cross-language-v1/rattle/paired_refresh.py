"""Interleave two local compiler services over one immutable Project per size."""

import argparse
from contextlib import ExitStack
from hashlib import sha256
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rattle.common import canonical, is_hex64, require
from rattle.edit_matrix import fixture, change, request
from rattle.latency import _component_stats
from rattle.refresh import compiler_hash, session

ARMS = ("baseline", "candidate")
PAIRS = 30


def summarize(rows):
    require(len(rows) == PAIRS, "wrong_pair_count")
    for i, row in enumerate(rows):
        require(
            row["first"] == ARMS[i % 2] and type(row["index"]) is int and row["index"] == i,
            "unbalanced_order",
        )
        require(all(type(row[k]) is int and row[k] > 0 for k in ARMS), "bad_pair_time")
    stats = {arm: _component_stats([row[arm] for row in rows], "warm") for arm in ARMS}
    stats["candidate_faster"] = sum(row["baseline"] > row["candidate"] for row in rows)
    stats["ties"] = sum(row["baseline"] == row["candidate"] for row in rows)
    return stats


def matched(clients):
    a, b = (clients[k].last_frame for k in ARMS)
    require(a == b, "different_service_bytes")
    return sha256(a).hexdigest()


def measure(executables, root, callers):
    project, path = fixture(root, callers)
    subprocess.run(
        [executables["baseline"], "fmt", project], check=True, timeout=30, stdout=subprocess.DEVNULL
    )
    manifest = (project / "semaprax.toml").read_text()
    original = {p: (project / p).read_text() for p in tomllib.loads(manifest)["sources"]}
    with ExitStack() as stack:
        sessions = {k: stack.enter_context(session(exe, project)) for k, exe in executables.items()}
        clients = {k: v[0] for k, v in sessions.items()}
        base = sessions["baseline"][1]
        opening = matched(clients)

        def pair(index, edit, source):
            nonlocal base
            sources = [dict(path=p, source=source if p == path else text) for p, text in original.items()]
            row = dict(
                index=index, edit=edit, first=ARMS[index % 2], source=sha256(source.encode()).hexdigest()
            )
            previous = base
            for arm in ARMS if index % 2 == 0 else reversed(ARMS):
                client = clients[arm]
                ticket = request(client, previous, manifest, sources)
                reply, times = client.receive(ticket)
                row[arm] = times["total"]
                if edit == "malformed":
                    require("error" in reply, "malformed_edit_accepted")
                else:
                    require("result" in reply, "valid_edit_rejected")
                    result = reply["result"]
                    require(
                        result["workspace_revision"] != previous
                        and not result["payload"]["generation_reused"],
                        "edit_not_adopted",
                    )
                    base = result["workspace_revision"]
            row["reply"] = matched(clients)
            row["workspace"] = base
            return row

        refused = pair(-2, "malformed", change(original[path], "malformed"))
        warmup = pair(-1, "warmup", change(original[path], "shared"))
        rows = []
        for i in range(PAIRS):
            # Each adjacent pair sees both driver orders and the same expression shape.
            expr = "right + left" if (i // 2) % 2 == 0 else "left + right"
            text = original[path].replace("left + right", f"{expr} + {i + 1}")
            rows.append(pair(i, "shared", text))
        require(len({r["workspace"] for r in [refused, warmup, *rows]}) == PAIRS + 2, "duplicate_revision")
        require(
            all((project / p).read_text() == s for p, s in original.items())
            and (project / "semaprax.toml").read_text() == manifest,
            "project_changed",
        )
        return dict(
            callers=callers,
            open_reply=opening,
            refused=refused,
            warmup=warmup,
            rows=rows,
            summary=summarize(rows),
        )


def verify(record):
    """Recount the archive without trusting its derived statistics."""
    require(
        record["schema"] == "semaprax.paired-refresh.v1"
        and record["units"] == "microseconds"
        and record["publication_authority"] is False,
        "invalid_archive",
    )
    hashes = record["compiler_sha256"]
    require(
        set(hashes) == set(ARMS)
        and all(is_hex64(d) for d in hashes.values())
        and len(set(hashes.values())) == 2,
        "bad_executables",
    )
    require([case["callers"] for case in record["cases"]] == [1, 100], "wrong_sizes")
    for case in record["cases"]:
        rows = case["rows"]
        require(canonical(case["summary"]) == canonical(summarize(rows)), "summary_mismatch")
        trace = [case["refused"], case["warmup"], *rows]
        require([r["edit"] for r in trace] == ["malformed", "warmup"] + ["shared"] * PAIRS, "wrong_edits")
        require(
            is_hex64(case["open_reply"])
            and all(
                is_hex64(r["reply"])
                and is_hex64(r["source"])
                and r["workspace"].startswith("sha256:")
                and is_hex64(r["workspace"][7:])
                for r in trace
            ),
            "bad_trace_digest",
        )
        for field in ("reply", "source", "workspace"):
            require(len({r[field] for r in trace}) == len(trace), "duplicate_trace_value", field)


def run(executables):
    hashes = {k: compiler_hash(v) for k, v in executables.items()}
    require(len(set(hashes.values())) == 2, "same_executable")
    with tempfile.TemporaryDirectory() as work:
        cases = []
        for callers in (1, 100):
            cases.append(measure(executables, Path(work), callers))
            print(callers, "callers complete", file=sys.stderr, flush=True)
    require(hashes == {k: compiler_hash(v) for k, v in executables.items()}, "compiler_changed")
    return dict(
        schema="semaprax.paired-refresh.v1",
        compiler_sha256=hashes,
        units="microseconds",
        host=[platform.system(), platform.release(), platform.machine(), platform.python_version()],
        cases=cases,
        publication_authority=False,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ARMS:
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    record = run({k: getattr(args, k).resolve(strict=True) for k in ARMS})
    verify(record)
    print(json.dumps(record, indent=2))
