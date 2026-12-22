"""Read-only checked Project dependency and supplied-subject comparison."""

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import sys
import tempfile
import tomllib

MAX_MANIFEST = 512 * 1024
MAX_FILE = 2 * 1024 * 1024
MAX_TOTAL = 8 * 1024 * 1024
MAX_REPORT = 4 * 1024 * 1024
CURSOR = re.compile(r"(sha256:[0-9a-f]{64}):(0|[1-9][0-9]*)\Z")
HASH = re.compile(r"sha256:[0-9a-f]{64}\Z")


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


def json_unique(data):
    def pairs(values):
        result = {}
        for key, value in values:
            require(key not in result, "duplicate JSON key")
            result[key] = value
        return result

    return json.loads(
        data,
        object_pairs_hook=pairs,
        parse_constant=lambda _: (_ for _ in ()).throw(
            ValueError("invalid JSON constant")
        ),
    )


def file_digest(path):
    require(path.is_absolute() and path.is_file(), "absolute compiler required")
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def safe_read(root, relative, limit):
    require(
        type(relative) is str
        and relative
        and "\\" not in relative
        and "\0" not in relative,
        "invalid relative path",
    )
    path = PurePosixPath(relative)
    require(
        not path.is_absolute()
        and all(part not in ("", ".", "..") for part in path.parts)
        and str(path) == relative,
        "noncanonical relative path",
    )
    current = root
    for part in path.parts:
        current = current / part
        require(not current.is_symlink(), "symlink refused")
    fd = os.open(
        current,
        os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_NOFOLLOW", 0),
    )
    try:
        info = os.fstat(fd)
        require(
            stat.S_ISREG(info.st_mode) and info.st_size <= limit,
            "invalid or oversized file",
        )
        with os.fdopen(fd, "rb", closefd=False) as stream:
            data = stream.read(limit + 1)
        require(len(data) <= limit, "file exceeds limit")
    finally:
        os.close(fd)
    return data


def flatten_table(value):
    require(type(value) is dict, "invalid dependency table")
    flat = {}

    def walk(table, prefix, depth):
        require(depth <= 16, "dependency name too deep")
        for key, item in table.items():
            require(type(key) is str and bool(key), "invalid dependency name")
            name = prefix + "." + key if prefix else key
            if type(item) is dict:
                walk(item, name, depth + 1)
            else:
                require(
                    type(item) is str and name not in flat,
                    "invalid or duplicate dependency",
                )
                flat[name] = item

    walk(value, "", 0)
    return flat


def inventory(root):
    require(
        root.is_absolute() and root.is_dir() and root.resolve(strict=True) == root,
        "absolute canonical project directory required",
    )
    manifest_bytes = safe_read(root, "semaprax.toml", MAX_MANIFEST)
    manifest = tomllib.loads(manifest_bytes.decode("utf-8"))
    require(
        manifest.get("schema") == "semaprax.manifest.v1", "unsupported project manifest"
    )
    modules = manifest.get("modules")
    require(
        type(modules) is dict and type(modules.get("sources")) is list,
        "missing source inventory",
    )
    sources = modules["sources"]
    require(
        1 <= len(sources) <= 16
        and all(type(p) is str for p in sources)
        and len(set(sources)) == len(sources),
        "invalid source inventory",
    )
    dep_table = flatten_table(manifest.get("dependencies", {}))
    subjects = flatten_table(manifest.get("dependency-sources", {}))
    require(
        type(dep_table) is dict
        and type(subjects) is dict
        and len(subjects) <= 4
        and all(type(k) is str and type(v) is str for k, v in dep_table.items())
        and all(type(k) is str and type(v) is str for k, v in subjects.items()),
        "invalid dependency inventory",
    )
    paths = ["semaprax.toml"] + sources + list(subjects.values())
    require(len(set(paths)) == len(paths), "duplicate held input path")
    held = {"semaprax.toml": manifest_bytes}
    total = len(manifest_bytes)
    for path in paths[1:]:
        held[path] = safe_read(root, path, min(MAX_FILE, MAX_TOTAL - total))
        total += len(held[path])
        require(total <= MAX_TOTAL, "held inputs exceed limit")
    entries = []
    for name, path in sorted(subjects.items()):
        data = held[path]
        envelope = json_unique(data)
        require(
            type(envelope) is dict
            and envelope.get("schema") == "semaprax.offline-semantic-package-subject.v3"
            and type(envelope.get("digest")) is str
            and HASH.fullmatch(envelope["digest"])
            and type(envelope.get("payload")) is dict,
            "invalid subject envelope",
        )
        payload = envelope["payload"]
        require(
            payload.get("schema") == envelope["schema"]
            and payload.get("package") == name
            and type(payload.get("version")) is str
            and type(payload.get("dependencies")) is list,
            "subject identity mismatch",
        )
        # Match src/project/external_dependencies.rs::dependency_path.
        raw_digest = envelope["digest"].removeprefix("sha256:")
        synthetic = f"dependencies/{raw_digest[:32]}/{raw_digest[32:]}.spx"
        entries.append(
            dict(
                name=name,
                path=path,
                version=payload["version"],
                checked_path=synthetic,
                subject_digest=envelope["digest"],
                bytes=len(data),
                sha256=digest(data),
                dependencies=payload["dependencies"],
            )
        )
    return held, dict(
        manifest=digest(manifest_bytes),
        sources=[dict(path=p, sha256=digest(held[p])) for p in sorted(sources)],
        declared=[dict(name=k, range=v) for k, v in sorted(dep_table.items())],
        subjects=entries,
    )


def parse_lock(raw):
    require(len(raw) <= MAX_REPORT and raw.endswith(b"\n"), "invalid lock output")
    lock = json_unique(raw)
    require(
        type(lock) is dict
        and set(lock) == {"schema", "digest", "bytes", "payload"}
        and lock["schema"] == "semaprax.project-lock.v1"
        and type(lock["payload"]) is dict,
        "foreign project lock",
    )
    payload = lock["payload"]
    body = encode(payload)[:-1]
    require(
        raw == encode(lock)
        and type(lock["bytes"]) is int
        and lock["bytes"] == len(body)
        and lock["digest"]
        == digest(
            b"semaprax.project-lock.v1\0" + len(body).to_bytes(8, "little") + body
        )
        and payload.get("schema") == lock["schema"],
        "invalid lock binding",
    )
    require(
        type(payload.get("package")) is dict
        and type(payload["package"].get("name")) is str
        and type(payload.get("dependencies")) is list
        and type(payload.get("targets")) is list
        and type(payload.get("capabilities")) is list
        and type(payload.get("source")) is dict
        and type(payload.get("program_root")) is str,
        "invalid checked lock fields",
    )
    return payload


def compiler_lock(compiler, root, scratch):
    with (
        tempfile.TemporaryFile(dir=scratch) as out,
        tempfile.TemporaryFile(dir=scratch) as err,
    ):
        proc = subprocess.run(
            [compiler, "lock", root],
            cwd=scratch,
            env={"LC_ALL": "C", "TMPDIR": str(scratch)},
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            timeout=90,
        )
        out.seek(0)
        err.seek(0)
        data, diagnostic = out.read(MAX_REPORT + 1), err.read(65537)
    require(
        len(data) <= MAX_REPORT and len(diagnostic) <= 65536, "compiler output bound"
    )
    require(proc.returncode == 0 and not diagnostic, "compiler refused project")
    return data


def snapshot(compiler, root, scratch, binary, *, expected_lock=None):
    held, metadata = inventory(root)
    wire = compiler_lock(compiler, root, scratch)
    payload = parse_lock(wire)
    if expected_lock is not None:
        require(wire == expected_lock, "stale or different project lock")
    require(
        payload["dependencies"] == metadata["declared"],
        "checked dependency inventory mismatch",
    )
    # The lock contains exact source rows but does not list subject coordinates;
    # their identities are associated only with this fresh successful Project run.
    checked_sources = payload["source"].get("files")
    expected = [row["path"] for row in metadata["sources"]]
    expected.extend(row["checked_path"] for row in metadata["subjects"])
    require(
        len(set(expected)) == len(expected)
        and type(checked_sources) is list
        and sorted(x["path"] for x in checked_sources) == sorted(expected),
        "checked source inventory mismatch",
    )
    repeated, again_metadata = inventory(root)
    require(held == repeated and metadata == again_metadata, "project input changed")
    second = compiler_lock(compiler, root, scratch)
    require(
        second == wire
        and inventory(root)[0] == held
        and file_digest(compiler) == binary,
        "project or compiler changed",
    )
    return dict(
        lock=digest(wire),
        program_root=payload["program_root"],
        interface_digest=payload["interface"]["digest"],
        package=payload["package"],
        targets=payload["targets"],
        capabilities=payload["capabilities"],
        **metadata,
    )


def changes(old, new):
    rows = []
    for category in ("declared", "subjects"):
        left = {x["name"]: x for x in old[category]}
        right = {x["name"]: x for x in new[category]}
        for key in sorted(left.keys() | right.keys()):
            before, after = left.get(key), right.get(key)
            if before != after:
                change = (
                    "added"
                    if before is None
                    else "removed"
                    if after is None
                    else "changed"
                )
                rows.append(
                    dict(
                        kind=category,
                        change=change,
                        name=key,
                        before=before,
                        after=after,
                    )
                )
    return rows


def impact_graph(snapshot):
    """Describe only edges between supplied, compiler-checked subjects."""
    subjects = {row["name"]: row for row in snapshot["subjects"]}
    require(len(subjects) == len(snapshot["subjects"]), "duplicate subject")
    edges = {}
    for name, subject in sorted(subjects.items()):
        rows = subject["dependencies"]
        require(type(rows) is list, "invalid dependency requirements")
        seen = set()
        for row in rows:
            require(
                type(row) is dict
                and set(row) == {"package", "range"}
                and type(row["package"]) is str
                and bool(row["package"])
                and type(row["range"]) is str
                and bool(row["range"])
                and row["package"] not in seen,
                "invalid or duplicate dependency requirement",
            )
            target = row["package"]
            require(
                target in subjects, "subject dependency missing from supplied closure"
            )
            seen.add(target)
            edges[(name, target)] = row["range"]

    paths = {name: [] for name in subjects}
    adjacency = {name: [] for name in subjects}
    for source, target in sorted(edges):
        adjacency[source].append(target)

    def visit(name, path):
        require(name not in path, "cyclic subject dependency graph")
        path = path + [name]
        require(len(path) <= len(subjects), "dependency path exceeds bound")
        paths[name].append(path)
        for child in adjacency[name]:
            visit(child, path)

    # Manifest declarations without supplied subjects are outside this graph.
    for root in sorted(
        row["name"] for row in snapshot["declared"] if row["name"] in subjects
    ):
        visit(root, [])
    require(all(paths.values()) or not subjects, "unreachable supplied subject")
    return edges, paths


def impact_changes(old, new):
    old_edges, old_paths = impact_graph(old)
    new_edges, new_paths = impact_graph(new)
    result = []
    for source, target in sorted(old_edges.keys() | new_edges.keys()):
        before, after = old_edges.get((source, target)), new_edges.get((source, target))
        if before != after:
            result.append(
                dict(
                    kind="requirement",
                    source=source,
                    name=target,
                    before=before,
                    after=after,
                )
            )
    old_subjects = {row["name"]: row for row in old["subjects"]}
    new_subjects = {row["name"]: row for row in new["subjects"]}
    for name in sorted(old_subjects.keys() | new_subjects.keys()):
        if old_subjects.get(name) != new_subjects.get(name) or old_paths.get(
            name, []
        ) != new_paths.get(name, []):
            result.append(
                dict(
                    kind="impact",
                    name=name,
                    before=old_paths.get(name, []),
                    after=new_paths.get(name, []),
                )
            )
    return result


def generate(compiler, before, after, scratch, impact=False):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    binary = file_digest(compiler)

    def read_side(label, path):
        try:
            return snapshot(compiler, path, scratch, binary)
        except ValueError as exc:
            raise ValueError(f"{label} project: {exc}") from exc

    old = read_side("baseline", before)
    new = read_side("candidate", after)
    require(
        old == read_side("baseline", before) and new == read_side("candidate", after),
        "project snapshots changed",
    )
    rows = changes(old, new)
    if impact:
        rows.extend(impact_changes(old, new))
    report = dict(
        schema="semaprax.project-dependency-review.v1",
        authority="none",
        compiler=binary,
        before=old,
        after=new,
        changes=rows,
        total=len(rows),
        manifest_changed=old["manifest"] != new["manifest"],
        sources_changed=old["sources"] != new["sources"],
        interface_changed=old["interface_digest"] != new["interface_digest"],
        program_root_changed=old["program_root"] != new["program_root"],
        package_changed=old["package"] != new["package"],
        targets_changed=old["targets"] != new["targets"],
        capabilities_changed=old["capabilities"] != new["capabilities"],
        nonclaims=[
            "no_compatibility_verdict",
            "no_registry_or_acquisition",
            "no_execution_or_authority",
        ],
    )
    if impact:
        report["schema"] = "semaprax.project-dependency-review.v2"
        report["nonclaims"].append(
            "dependency_paths_are_not_compatibility_or_resolution"
        )
    wire = encode(report)
    require(len(wire) <= MAX_REPORT, "report exceeds limit")
    return wire


def page(full, after, budget):
    require(type(budget) is int and 1 <= budget <= MAX_REPORT, "invalid budget")
    report = json_unique(full)
    identity = digest(full)
    if after is None:
        offset = 0
    else:
        found = CURSOR.fullmatch(after)
        require(
            found is not None and found[1] == identity, "stale or invalid continuation"
        )
        offset = int(found[2])
    rows = report["changes"]
    require(offset <= len(rows), "continuation beyond results")

    def render(end):
        return encode(
            dict(
                schema=(
                    "semaprax.project-dependency-review-page.v2"
                    if report.get("schema") == "semaprax.project-dependency-review.v2"
                    else "semaprax.project-dependency-review-page.v1"
                ),
                authority="none",
                receipt=identity,
                compiler=report["compiler"],
                before=report["before"]["lock"],
                after=report["after"]["lock"],
                total=len(rows),
                offset=offset,
                next=identity + ":" + str(end) if end < len(rows) else None,
                **{
                    key: report[key]
                    for key in (
                        "manifest_changed",
                        "sources_changed",
                        "interface_changed",
                        "program_root_changed",
                    )
                    if key in report
                },
                package_changed=report["package_changed"],
                targets_changed=report["targets_changed"],
                capabilities_changed=report["capabilities_changed"],
                rows=rows[offset:end],
            )
        )

    end = offset
    require(len(render(end)) <= budget, "budget cannot hold header")
    while end < len(rows) and len(render(end + 1)) <= budget:
        end += 1
    require(end > offset or offset == len(rows), "budget cannot hold next complete row")
    return render(end)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--impact", action="store_true")
    parser.add_argument("--after-cursor")
    parser.add_argument("--max-bytes", type=int, default=8192)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        require(
            not args.full or args.after_cursor is None,
            "full report cannot use a cursor",
        )
        if args.verify:
            require(
                args.verify.is_file() and args.verify.stat().st_size <= MAX_REPORT,
                "invalid receipt",
            )
            prior = args.verify.read_bytes()
        else:
            prior = None
        wire = generate(
            args.compiler, args.before, args.after, args.scratch, args.impact
        )
        require(prior is None or wire == prior, "stale or different receipt")
        sys.stdout.buffer.write(
            wire if args.full else page(wire, args.after_cursor, args.max_bytes)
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
        print(f"dependency review refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
