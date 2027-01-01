"""Find every dependency path from one consumer Project to a package.

The caller supplies a private copy whose semaprax.lock the compiler has
already verified. This module reads files only. It does not replay subject
digests or version ranges, and it grants no authority.
"""

from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import stat

MAX_DEPTH = 8  # packages on one path, the direct root and the target included
MAX_PATHS = 64
MAX_NODES = 64
MAX_MANIFEST = 64 << 10
MAX_SUBJECT = 17 << 20
MAX_PATH_BYTES = 240
MANIFESTS = {"semaprax.manifest.v1", "semaprax.manifest.v2"}
SUBJECTS = {
    "semaprax.offline-semantic-package-subject.v3",
    "semaprax.offline-semantic-package-subject.v4",
    "semaprax.offline-semantic-package-subject.v5",
    "semaprax.offline-semantic-package-subject.v6",
}
NAME = re.compile(r"[a-z][a-z0-9_-]*(\.[a-z0-9_-]+)*")
HEADER = re.compile(r"\[([a-z][a-z-]*)\]")
ASSIGNMENT = re.compile(r"([a-z0-9._-]+) = (.+)")
TEXT = re.compile(r'"([^"\\]*)"')


def _require(condition, message):
    if not condition:
        raise ValueError(message)


def _name(value):
    _require(
        type(value) is str
        and len(value) <= 128
        and NAME.fullmatch(value)
        and value[-1] not in "-_",
        f"invalid package name: {value!r}",
    )
    return value


def _read(root, relative, limit):
    """Read one regular file below root without following any symlink."""
    parts = relative.split("/")
    _require(
        relative.isprintable()
        and "\\" not in relative
        and len(relative.encode("utf-8")) <= MAX_PATH_BYTES
        and all(part not in ("", ".", "..") for part in parts),
        f"not a canonical relative path: {relative!r}",
    )
    try:
        with ExitStack() as stack:

            def opened(path, flags, parent=None):
                fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | flags, dir_fd=parent)
                stack.callback(os.close, fd)
                return fd

            directory = opened(root, os.O_DIRECTORY)
            for part in parts[:-1]:
                directory = opened(part, os.O_DIRECTORY, directory)
            fd = opened(parts[-1], os.O_NONBLOCK, directory)
            info = os.fstat(fd)
            _require(
                stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                f"not a private regular file: {relative}",
            )
            with os.fdopen(fd, "rb", closefd=False) as stream:
                raw = stream.read(limit + 1)
    except OSError as error:
        raise ValueError(f"cannot read {relative}: {error.strerror}") from error
    _require(len(raw) <= limit, f"file exceeds {limit} bytes: {relative}")
    return raw.decode("utf-8")  # UnicodeDecodeError is a ValueError


def _tables(text):
    """Parse the one-line manifest grammar.

    Keys stay flat. A TOML parser nests dotted keys, so it would refuse the
    valid pair `acme` and `acme.math`.
    """
    _require(text.endswith("\n"), "manifest must end with LF")
    first, *lines = text[:-1].split("\n")
    schema = ASSIGNMENT.fullmatch(first)
    value = TEXT.fullmatch(schema[2]) if schema and schema[1] == "schema" else None
    _require(value, "manifest must start with its schema")
    if re.fullmatch(r"semaprax\.project\.v[1-9][0-9]*", value[1]):
        return {}  # the frozen layouts have no dependency tables
    _require(value[1] in MANIFESTS, f"unsupported manifest: {value[1]}")
    tables, current = {}, None
    for line in lines:
        if not line:
            continue
        if header := HEADER.fullmatch(line):
            _require(header[1] not in tables, f"duplicate table: {header[1]}")
            current = tables[header[1]] = {}
            continue
        row = ASSIGNMENT.fullmatch(line)
        _require(row and current is not None, "manifest line is not canonical")
        _require(row[1] not in current, f"duplicate manifest key: {row[1]}")
        current[row[1]] = row[2]
    return tables


def _rows(table):
    rows = {}
    for name, value in table.items():
        text = TEXT.fullmatch(value)
        _require(text, f"dependency {name} must be one string")
        rows[_name(name)] = text[1]
    return rows


def _unique(pairs):
    value = dict(pairs)
    _require(len(value) == len(pairs), "duplicate JSON key in package subject")
    return value


def _dependencies(text, package):
    """Return the direct dependency names one subject declares."""
    try:
        subject = json.loads(text, object_pairs_hook=_unique)
    except RecursionError as error:
        raise ValueError(f"package subject is nested too deeply: {package}") from error
    _require(
        type(subject) is dict
        and type(subject.get("schema")) is str
        and subject["schema"] in SUBJECTS
        and type(subject.get("payload")) is dict,
        f"unsupported package subject: {package}",
    )
    payload = subject["payload"]
    _require(
        payload.get("schema") == subject["schema"]
        and payload.get("package") == package,
        f"package subject does not describe {package}",
    )
    if subject["schema"].endswith((".v5", ".v6")):
        _require(
            type(payload.get("inputs")) is list
            and type(payload.get("objects")) is list
            and 1 <= len(payload["inputs"]) == len(payload["objects"]) <= 3,
            "unsupported package subject input table",
        )
    rows = payload.get("dependencies")
    _require(
        type(rows) is list
        and all(
            type(row) is dict and row.keys() == {"package", "range"} for row in rows
        ),
        f"invalid dependencies in package subject: {package}",
    )
    return [_name(row["package"]) for row in rows]


def paths(
    roots: list[str], edges: dict[str, list[str]], package: str
) -> list[list[str]]:
    """Return every root-to-package path, sorted. Every node needs an edges row.

    Cycles and depth are checked on the whole graph, unrelated branches
    included.
    """
    _require(len(edges) <= MAX_NODES, f"graph exceeds {MAX_NODES} packages")
    for names in (roots, *edges.values()):
        _require(len(set(names)) == len(names), "duplicate dependency")
        for name in names:
            _require(name in edges, f"closure has no package {name}")

    heights, active = {}, set()

    def height(name):
        _require(name not in active, f"dependency cycle through {name}")
        if name not in heights:
            active.add(name)
            heights[name] = 1 + max(map(height, edges[name]), default=0)
            active.remove(name)
        return heights[name]

    _require(
        max(map(height, edges), default=0) <= MAX_DEPTH,
        f"dependency depth exceeds {MAX_DEPTH} packages",
    )

    # Walk only packages that lead to the target. Each branch then yields a
    # path, so MAX_PATHS also bounds the work.
    leads = {}
    for name in sorted(edges, key=heights.__getitem__):
        leads[name] = name == package or any(leads[need] for need in edges[name])
    found = []

    def walk(name, prefix):
        path = [*prefix, name]
        if name == package:
            _require(len(found) < MAX_PATHS, f"more than {MAX_PATHS} dependency paths")
            found.append(path)
            return
        for need in edges[name]:
            if leads[need]:
                walk(need, path)

    for root in roots:
        if leads[root]:
            walk(root, [])
    return sorted(found)


def discover(root: Path, package: str) -> list[list[str]]:
    """Return every path from a direct dependency of the Project to package.

    An unrelated Project gives []. Any refusal raises ValueError.
    """
    _require(
        not _name(package).startswith("std."),
        "bundled std packages are not release targets",
    )
    tables = _tables(_read(root, "semaprax.toml", MAX_MANIFEST))
    _require(
        not tables.keys() & {"test-dependencies", "test-dependency-sources"},
        "test dependencies are not supported",
    )
    direct = _rows(tables.get("dependencies", {}))
    sources = _rows(tables.get("dependency-sources", {}))
    _require(len(sources) <= MAX_NODES, f"graph exceeds {MAX_NODES} packages")

    def external(names):
        # Bundled packages have no subject. Any other missing one is refused.
        return [n for n in names if n in sources or not n.startswith("std.")]

    edges = {}
    for name, path in sources.items():
        _require(path.endswith(".json"), f"subject path must end in .json: {name}")
        edges[name] = external(_dependencies(_read(root, path, MAX_SUBJECT), name))
    return paths(external(direct), edges, package)
