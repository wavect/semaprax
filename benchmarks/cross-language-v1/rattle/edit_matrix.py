"""Finite edit traces. Every retained reply has an independent fresh reference."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import resource
import select
import subprocess
import sys
import tempfile
import time
import tomllib

from refresh import PROJECT, session, _component_stats

EDITS = ("comment", "unrelated", "shared", "contract", "malformed", "repaired")


def fixture(root, callers):
    if not callers:
        return PROJECT, "src/core.spx"
    directory = root / f"clients{callers}"
    directory.mkdir()
    (directory / "semaprax.toml").write_text(
        'schema = "semaprax.project.v1"\nname = "clients"\nentry = "clients.app"\n'
        'sources = ["app.spx", "tests.spx"]\nweb_exports = ["clients.add"]\ntests = ["clients.tests"]\n'
    )
    (directory / "tests.spx").write_text(
        'module clients.tests;\n@id("clients.tests.main") fn main() -> i64 { 0 }\n'
    )
    src = 'module clients.app;\n@id("clients.add") fn add(left: i64, right: i64) -> i64 { left + right }\n'
    src += '@id("clients.minus") fn minus(left: i64, right: i64) -> i64 { left - right }\n'
    src += "".join(
        f'@id("clients.f{i}") fn f{i}() -> i64 {{ add(40, 2) }}\n' for i in range(callers)
    )
    src += (
        '@id("clients.main") fn main() -> i64 { '
        + " + ".join(f"f{i}()" for i in range(callers))
        + " }\n"
    )
    (directory / "app.spx").write_text(src)
    return directory, "app.spx"


def change(original, edit):
    replacement = {
        "comment": original + "// edited\n",
        "unrelated": original.replace("left - right", "left - right + 0"),
        "shared": original.replace("left + right", "right + left"),
        "contract": original.replace(
            "right: i64) -> i64", "right: i64) -> i64\n    requires right >= 0", 1
        ),
        "malformed": original.replace("left + right", "left +"),
        "repaired": original.replace("left + right", "left + right + 0"),
    }[edit]
    if replacement == original:
        raise ValueError(edit)
    return replacement


def request(proc, base, manifest, sources, serial):
    start = time.monotonic_ns()
    body = (
        json.dumps(
            dict(
                jsonrpc="2.0",
                method="workspace/refresh",
                id=serial,
                params=dict(expected_workspace_revision=base, manifest=manifest, sources=sources),
            )
        ).encode()
        + b"\n"
    )
    encoded = time.monotonic_ns()
    proc.stdin.write(body)
    proc.stdin.flush()
    return serial, start, encoded


def receive(proc, ticket):
    serial, start, encoded = ticket
    if not select.select([proc.stdout], [], [], 30)[0]:
        raise TimeoutError(serial)
    reply = json.loads(proc.stdout.readline(4 << 20))
    end = time.monotonic_ns()
    if reply.get("id") != serial:
        raise ValueError("unmatched reply")
    if "error" in reply:
        observed = reply["error"]
    else:
        result = reply["result"]
        if result["authority"] is not False:
            raise ValueError("authority")
        observed = {
            k: result[k] for k in ("project_revision", "workspace_revision", "image_digest")
        }
    return observed, [(encoded - start) // 1000, (end - start) // 1000]


def matrix(exe, root, callers, repeats):
    project, path = fixture(root, callers)
    if callers:
        subprocess.run([exe, "fmt", project], check=True, stdout=subprocess.DEVNULL)
    manifest = (project / "semaprax.toml").read_text()
    original = {p: (project / p).read_text() for p in tomllib.loads(manifest)["sources"]}
    versions = {
        k: [dict(path=p, source=change(s, k) if p == path else s) for p, s in original.items()]
        for k in EDITS
    }
    reference = {}
    cold = {}
    for edit, sources in versions.items():
        with session(exe, project) as (proc, base, setup):
            ref, times = receive(proc, request(proc, base, manifest, sources, 1))
            if ("workspace_revision" in ref) == (edit == "malformed"):
                raise ValueError((edit, ref))
            reference[edit] = ref
            cold[edit] = [setup, *times]
    samples = {k: [] for k in EDITS}
    with session(exe, project) as (proc, base, setup):
        for i in range(repeats + 1):
            for j, (edit, sources) in enumerate(versions.items()):
                ticket = request(proc, base, manifest, sources, 10 * i + j)
                observed, times = receive(proc, ticket)
                if observed != reference[edit]:
                    raise ValueError((edit, observed, reference[edit]))
                base = observed.get("workspace_revision", base)
                samples[edit].append(times)
        # Both requests use the last valid revision. The first is malformed,
        # so the service must leave that revision intact for the second edit.
        first = request(proc, base, manifest, versions["malformed"], 998)
        second = request(proc, base, manifest, versions["shared"], 999)
        discarded, _ = receive(proc, first)
        accepted, _ = receive(proc, second)
        if discarded != reference["malformed"] or accepted != reference["shared"]:
            raise ValueError("overlapping revisions")
    return dict(
        setup=setup,
        fresh=cold,
        stale_dropped=1,
        reference_hashes={
            k: hashlib.sha256(json.dumps(v, sort_keys=True).encode()).hexdigest()
            for k, v in reference.items()
        },
        samples=samples,
        summary={k: _component_stats([x[1] for x in v[1:]], "warm") for k, v in samples.items()},
    )


def run(exe, repeats):
    data = dict(
        schema="semaprax.edit-matrix.v1",
        units="microseconds",
        repeats=repeats,
        host=[platform.system(), platform.release(), platform.machine()],
        compiler=hashlib.sha256(exe.read_bytes()).hexdigest(),
        publication_authority=False,
        solver_starts=0,
        cache_hits=None,
        projects={},
    )
    with tempfile.TemporaryDirectory() as work:
        for name, clients in [("tiny", 1), ("multi", 0), ("fanout", 100)]:
            data["projects"][name] = matrix(exe, Path(work), clients, repeats)
            print(name, "complete", file=sys.stderr, flush=True)
    data["max_child_rss_native_units"] = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    print(
        json.dumps(run(args.compiler.resolve(strict=True), 1 if args.smoke else 30), sort_keys=True)
    )
