"""Bounded inputs, package subjects and compiler checks for checkpoints."""

import hashlib
import json
import os
from pathlib import Path
import re
import stat
import struct
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "agent_inbox"))
import inbox  # noqa: E402

Refusal = inbox.InboxError
require = inbox._require
encode = inbox._encode

CONFIG = "semaprax.packages.json"
CONFIG_SCHEMA = "semaprax.package-workspace.v1"
SUBJECT = re.compile(
    r'\{"schema":"(semaprax\.offline-semantic-package-subject\.v3)",'
    r'"digest":"(sha256:[0-9a-f]{64})","bytes":([0-9]+),"payload":'
)
NAME = re.compile(r"[a-z][a-z0-9_-]*(\.[a-z0-9_-]+)*")
VERSION = re.compile(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}")
RANGE = re.compile(r"[=~^]" + VERSION.pattern)
MAX_CONFIG = 1024 * 1024
MAX_SOURCE = 1024 * 1024
MAX_SUBJECT = 17 * 1024 * 1024
MAX_PACKAGES = 4
TAIL = ',"dependencies":[],"capabilities":['
CONTRACT_REASONS = {
    "preconditions_changed",
    "postconditions_changed",
    "invariants_changed",
}


def sha256(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def relative(value):
    """Validate one canonical relative path and return it."""
    require(
        type(value) is str
        and value.isprintable()
        and "\\" not in value
        and all(part not in ("", ".", "..") for part in value.split("/"))
        and not any(part.casefold() == ".git" for part in value.split("/")),
        "invalid",
        f"not a canonical relative path: {value!r}",
    )
    return value


def locate(root, rel):
    """Join rel to root, refusing a symlink in any existing component."""
    path = Path(root)
    for part in relative(rel).split("/"):
        path = path / part
        require(not path.is_symlink(), "invalid", f"symlink is not admitted: {rel}")
    return path


def read_file(root, rel, limit=MAX_SOURCE):
    path = locate(root, rel)
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except FileNotFoundError:
        raise Refusal("missing", f"file does not exist: {rel}") from None
    with os.fdopen(fd, "rb") as stream:
        require(
            stat.S_ISREG(os.fstat(fd).st_mode), "invalid", f"not a regular file: {rel}"
        )
        raw = stream.read(limit + 1)
    require(len(raw) <= limit, "limit", f"file exceeds {limit} bytes: {rel}")
    return raw


def _unique(pairs):
    value = dict(pairs)
    require(len(value) == len(pairs), "invalid", "duplicate JSON key")
    return value


def parse_json(raw, label):
    try:
        return json.loads(raw, object_pairs_hook=_unique)
    except (ValueError, RecursionError) as error:
        raise Refusal("invalid", f"{label} is not valid JSON") from error


def _inside(path, base):
    path, base = path.casefold(), base.casefold()
    return base == "." or path == base or path.startswith(base + "/")


class Workspace:
    """Explicit package directories. The deepest registered path owns a file."""

    def __init__(self, root):
        self.root = Path(root)
        value = parse_json(read_file(self.root, CONFIG, MAX_CONFIG), CONFIG)
        require(
            type(value) is dict
            and value.keys() == {"schema", "packages"}
            and value["schema"] == CONFIG_SCHEMA
            and type(value["packages"]) is dict,
            "invalid",
            f"{CONFIG} must contain schema {CONFIG_SCHEMA} and packages",
        )
        self.packages = value["packages"]
        seen = set()
        for name, row in self.packages.items():
            require(NAME.fullmatch(name), "invalid", f"invalid package name: {name!r}")
            require(
                type(row) is dict
                and row.keys()
                in ({"path"}, {"path", "source", "version", "dependencies"}),
                "invalid",
                f"package {name} needs path alone, or path, source, version and dependencies",
            )
            if row["path"] != ".":
                relative(row["path"])
            key = str(row["path"]).casefold()
            require(key not in seen, "invalid", f"duplicate package path: {key}")
            seen.add(key)
            if "source" in row:
                self._library(name, row)

    @staticmethod
    def _library(name, row):
        relative(row["source"])
        require(
            type(row["version"]) is str and VERSION.fullmatch(row["version"]),
            "invalid",
            f"package {name} needs a canonical x.y.z version",
        )
        needs = row["dependencies"]
        require(
            type(needs) is dict
            and name not in needs
            and all(
                NAME.fullmatch(key) and type(value) is str and RANGE.fullmatch(value)
                for key, value in needs.items()
            ),
            "invalid",
            f"package {name} has an invalid dependency range",
        )

    def row(self, name, library):
        row = self.packages.get(name)
        require(row is not None, "missing", f"package is not registered: {name}")
        require(
            ("source" in row) == library,
            "invalid",
            f"{name} is not a {'provider package' if library else 'consumer project'}",
        )
        return row

    def path(self, name, rel):
        base = self.packages[name]["path"]
        full = relative(rel) if base == "." else f"{base}/{relative(rel)}"
        require(
            self.owner(full) == name,
            "scope",
            f"{full} belongs to nested package {self.owner(full)}",
        )
        return full

    def owner(self, path):
        owners = [
            name for name, row in self.packages.items() if _inside(path, row["path"])
        ]
        return max(
            owners,
            key=lambda name: (
                self.packages[name]["path"] != ".",
                len(self.packages[name]["path"]),
            ),
            default=None,
        )


def _subject_digest(schema, payload):
    raw = payload.encode("utf-8")
    framed = schema.encode() + b"\0" + struct.pack("<Q", len(raw)) + raw
    return sha256(framed), len(raw)


def _payload(raw):
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as error:
        raise Refusal("mutated", "package subject is not UTF-8") from error
    head = SUBJECT.match(text)
    require(head and text.endswith("}"), "mutated", "package subject wire is invalid")
    payload = text[head.end() : -1]
    require(
        _subject_digest(head[1], payload) == (head[2], int(head[3])),
        "mutated",
        "package subject digest does not match its payload",
    )
    return head[1], head[2], payload


def declare(raw, dependencies):
    """Bind dependency ranges into a compiler subject. The compiler replays it."""
    schema, _, payload = _payload(raw)
    before, found, after = payload.rpartition(TAIL)
    require(found, "invalid", "compiler subject already has dependencies")
    rows = [
        {"package": name, "range": dependencies[name]} for name in sorted(dependencies)
    ]
    text = json.dumps(rows, separators=(",", ":"))
    payload = before + TAIL.replace("[]", text, 1) + after
    digest, size = _subject_digest(schema, payload)
    return (
        f'{{"schema":"{schema}","digest":"{digest}","bytes":{size},"payload":{payload}}}'
    ).encode("utf-8")


def facts(raw):
    """Read the identity facts and embedded source of one intact subject."""
    _, digest, payload = _payload(raw)
    value = parse_json(payload, "package subject")
    try:
        return {
            "package": value["package"],
            "version": value["version"],
            "subject_digest": digest,
            "dependencies": {
                row["package"]: row["range"] for row in value["dependencies"]
            },
            "capabilities": value["capabilities"],
        }, value["report"]["payload"]["source"]["text"]
    except (KeyError, TypeError) as error:
        raise Refusal("mutated", "package subject facts are missing") from error


def reachable(roots, edges):
    """Walk exact package edges; a missing node is a refused closure."""
    pending, seen = list(roots), set()
    while pending:
        name = pending.pop()
        require(name in edges, "missing", f"closure has no package {name}")
        if name not in seen:
            seen.add(name)
            pending.extend(edges[name])
    return seen


class Compiler:
    """One explicit compiler binary, run without the caller's environment."""

    def __init__(self, path):
        self.path = Path(path)
        require(
            self.path.is_absolute() and self.path.is_file(),
            "invalid",
            "--compiler must be an absolute path to a file",
        )
        self.digest = self._hash()

    def _hash(self):
        with self.path.open("rb") as stream:
            return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()

    def unchanged(self):
        require(self._hash() == self.digest, "stale", "compiler changed during check")

    def run(self, cwd, *args, codes=(0,)):
        environment = {"PATH": os.defpath, "LC_ALL": "C", "TMPDIR": str(cwd)}
        try:
            result = subprocess.run(
                [self.path, *args],
                cwd=cwd,
                env=environment,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=120,
            )
        except subprocess.TimeoutExpired:
            raise Refusal("timeout", f"compiler timed out: {args[0]}") from None
        if codes is not None and result.returncode not in codes:
            detail = result.stderr[:4000].decode("utf-8", "replace").strip()
            raise Refusal("rejected", f"compiler refused {' '.join(args)}\n{detail}")
        return result


def write_tree(root, files):
    for rel, raw in files.items():
        path = root / relative(rel)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)


def probe(compiler, root, package, version, subjects):
    """Make the ordinary Project checker resolve and link the whole closure."""
    sources = {name: f"vendor/{name}.subject.json" for name in sorted(subjects)}
    main = '\n\n@id("checkpoint.probe.{0}.main")\nfn main() -> i64\n{{\n    0\n}}\n'
    manifest = f"""schema = "semaprax.manifest.v1"

[package]
name = "checkpoint-probe"
version = "0.1.0"

[modules]
entry = "checkpoint.probe.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["checkpoint.probe.tests"]

[exports]
web = ["checkpoint.probe.app.main"]

[dependencies]
{package} = "={version}"

[dependency-sources]
""" + "".join(f'{name} = "{path}"\n' for name, path in sources.items())
    write_tree(
        root,
        {
            "semaprax.toml": manifest.encode(),
            "src/app.spx": ("module checkpoint.probe.app;" + main.format("app")).encode(),
            "src/tests.spx": (
                "module checkpoint.probe.tests;" + main.format("tests")
            ).encode(),
        }
        | {path: subjects[name] for name, path in sources.items()},
    )
    compiler.run(root, "check", "semaprax.toml")


def compare(compiler, work, before, after, direct):
    """Describe every package, including those whose interface did not change."""
    old = {name: facts(raw) for name, raw in before.items()}
    new = {name: facts(raw) for name, raw in after.items()}
    changed = {
        name for name in old.keys() | new.keys() if before.get(name) != after.get(name)
    }
    graphs = [{n: f[0]["dependencies"] for n, f in side.items()} for side in (old, new)]
    rows = []
    for name in sorted(old.keys() | new.keys()):
        row = {
            "package": name,
            "direct": name in direct,
            "before": old[name][0] if name in old else None,
            "after": new[name][0] if name in new else None,
            "source_changed": None,
            "interface": None,
            "contract_changes": [],
            "transitive_changed": sorted(
                set().union(*(reachable([name], g) for g in graphs if name in g))
                & changed - {name}
            ),
        }
        if name not in old:
            row["status"] = "added"
        elif name not in new:
            row["status"] = "removed"
        else:
            row["status"] = "changed" if name in changed else "unchanged"
            row["source_changed"] = old[name][1] != new[name][1]
            (work / "before.spx").write_text(old[name][1], encoding="utf-8", newline="")
            (work / "after.spx").write_text(new[name][1], encoding="utf-8", newline="")
            result = compiler.run(
                work,
                "doc",
                "--diff",
                "before.spx",
                "after.spx",
                "--max-bytes",
                str(1024 * 1024),
                codes=(0, 1),
            )
            report = parse_json(result.stdout, "compiler interface diff")
            require(
                type(report) is dict
                and report.get("schema") == "semaprax.interface-diff.v1",
                "invalid",
                "compiler returned an unknown interface diff",
            )
            row["interface"] = report
            row["contract_changes"] = [
                change["id"]
                for change in report["changes"]
                if CONTRACT_REASONS & set(change["reasons"])
            ]
        rows.append(row)
    return rows
