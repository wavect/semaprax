"""Explicit package checkpoints, advisory claims and scoped Git operations."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import secrets
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import closure  # noqa: E402
from closure import Refusal, encode, inbox, read_file, require, sha256  # noqa: E402
from git_scope import PackageGit  # noqa: E402

STATE = "state.json"
STATE_SCHEMA = "semaprax.package-checkpoint-store.v1"
CHECKPOINT_SCHEMA = "semaprax.package-checkpoint.v1"
PIN = "semaprax.checkpoints.json"
PIN_SCHEMA = "semaprax.checkpoint-pin.v1"
REFRESH_SCHEMA = "semaprax.checkpoint-refresh.v1"
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")
MIN_TTL, MAX_TTL = 60, 86400
ROW = re.compile(r'([a-z][a-z0-9._-]*) = "([^"\\]*)"')


def _table(text, header):
    """Read string rows from one canonical table. The compiler checks the rest."""
    lines, rows = iter(text.split("\n")), {}
    if header not in lines:  # Advances the iterator past the header.
        return rows
    for line in lines:
        if not line:
            break
        match = ROW.fullmatch(line)
        require(match, "invalid", f"unsupported row in {header}: {line!r}")
        rows[match[1]] = match[2]
    return rows


class Project:
    """Exact manifest and source bytes of one consumer."""

    def __init__(self, workspace, name):
        workspace.row(name, library=False)
        self.workspace, self.name = workspace, name
        raw = self.read("semaprax.toml")
        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError as error:
            raise Refusal("invalid", "semaprax.toml is not UTF-8") from error
        require(
            text.startswith('schema = "semaprax.manifest.v1"\n'),
            "unsupported",
            "consumer must use the semaprax.manifest.v1 table layout",
        )
        for table in ("dependency-policy", "test-dependency-sources"):
            require(
                f"\n[{table}]\n" not in text,
                "unsupported",
                f"checkpoint consumers do not support [{table}]",
            )
        sources = re.findall(r"^sources = (\[.*\])$", text, re.MULTILINE)
        require(len(sources) == 1, "invalid", "manifest needs one sources list")
        names = closure.parse_json(sources[0], "manifest sources")
        require(len(names) <= 16, "limit", "manifest lists more than 16 sources")
        self.files = {"semaprax.toml": raw} | {path: self.read(path) for path in names}
        self.rows = _table(text, "[dependency-sources]")
        self.direct = {
            name
            for name in _table(text, "[dependencies]")
            if not name.startswith("std.")
        }
        require(
            len({path.casefold() for path in self.rows.values()} | {PIN.casefold()})
            == len(self.rows) + 1
            and not self.files.keys() & set(self.rows.values()),
            "invalid",
            "dependency source paths must be distinct from each other and project files",
        )
        for path in self.rows.values():
            workspace.path(name, path)

    def read(self, rel, limit=closure.MAX_SOURCE):
        return read_file(
            self.workspace.root, self.workspace.path(self.name, rel), limit
        )

    def digest(self):
        return sha256(encode({path: sha256(raw) for path, raw in self.files.items()}))

    def pin(self):
        try:
            raw = self.read(PIN)
        except Refusal as error:
            if error.code == "missing":
                return None
            raise
        value = closure.parse_json(raw, PIN)
        require(
            type(value) is dict
            and value.keys() == {"schema", "checkpoints"}
            and value["schema"] == PIN_SCHEMA
            and type(value["checkpoints"]) is list
            and encode(value) + b"\n" == raw,
            "mutated",
            f"{PIN} is not canonical",
        )
        return value["checkpoints"]

    def vendored(self, name):
        try:
            return self.read(self.rows[name], closure.MAX_SUBJECT)
        except Refusal as error:
            if error.code == "missing":
                return None
            raise


class Store:
    def __init__(self, root, clock=time.time):
        self.root, self.clock = Path(root), clock
        os.close(inbox._open_root(str(root)))
        self._workspace = None

    @contextmanager
    def _locked(self):
        fd = inbox._open_root(str(self.root))
        try:
            inbox._lock(fd)
            yield fd
        finally:
            os.close(fd)

    def _replace(self, path, raw):
        """Durably replace one file without exposing partial bytes."""
        handle, temporary = tempfile.mkstemp(prefix=".checkpoint-", dir=path.parent)
        try:
            with os.fdopen(handle, "wb") as stream:
                stream.write(raw)
                stream.flush()
                os.fchmod(stream.fileno(), 0o600 if path.parent == self.root else 0o644)
                inbox._sync(stream.fileno())
            os.replace(temporary, path)
        except BaseException:
            Path(temporary).unlink(missing_ok=True)
            raise
        self._sync_directory(path.parent)

    @staticmethod
    def _sync_directory(path):
        fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
        try:
            inbox._sync(fd)
        finally:
            os.close(fd)

    def init(self, workspace):
        root = Path(workspace)
        require(
            root.is_absolute() and root.is_dir() and root == root.resolve(),
            "invalid",
            "workspace must be an absolute directory with no symlinks",
        )
        require(
            not root.is_relative_to(self.root) and not self.root.is_relative_to(root),
            "invalid",
            "store and workspace must not contain each other",
        )
        closure.Workspace(root)
        with self._locked():
            require(
                not any(self.root.iterdir()), "exists", "init requires an empty store"
            )
            (self.root / "checkpoints").mkdir(mode=0o700)
            self._save({"workspace": str(root), "claims": []})
        return {"initialized": True}

    def _save(self, state):
        self._replace(self.root / STATE, encode({"schema": STATE_SCHEMA, **state}))

    def _state(self):
        raw = read_file(self.root, STATE, closure.MAX_CONFIG)
        value = closure.parse_json(raw, STATE)
        fields = {"agent", "claim", "expires", "package", "path"}
        require(
            type(value) is dict
            and value.keys() == {"schema", "workspace", "claims"}
            and value.pop("schema") == STATE_SCHEMA
            and type(value["workspace"]) is str
            and type(value["claims"]) is list
            and all(
                type(row) is dict
                and row.keys() == fields
                and type(row["expires"]) is int
                and all(type(row[key]) is str for key in fields - {"expires"})
                for row in value["claims"]
            ),
            "malformed",
            "store state is malformed; it was left unchanged",
        )
        return value

    @property
    def workspace(self):
        if self._workspace is None:
            self._workspace = closure.Workspace(self._state()["workspace"])
        return self._workspace

    # Claims

    def _expiry(self, ttl):
        require(
            MIN_TTL <= ttl <= MAX_TTL,
            "invalid",
            f"ttl must be {MIN_TTL} to {MAX_TTL} seconds",
        )
        return int(self.clock()) + ttl

    def claim(self, package, agent, ttl):
        require(
            inbox._matches(inbox.NAME, agent), "invalid", "invalid agent name"
        )
        require(
            package in self.workspace.packages,
            "missing",
            f"package is not registered: {package}",
        )
        path = self.workspace.packages[package]["path"]
        row = {
            "agent": agent,
            "claim": secrets.token_hex(16),
            "expires": self._expiry(ttl),
            "package": package,
            "path": path,
        }
        with self._locked():
            state = self._state()
            kept = []
            for other in state["claims"]:
                if other["expires"] <= self.clock():
                    continue
                require(
                    other["package"] != package
                    and other["path"].casefold() != path.casefold(),
                    "conflict",
                    f"{other['package']} is claimed by {other['agent']}"
                    f" until {other['expires']}",
                )
                kept.append(other)
            self._save({**state, "claims": [*kept, row]})
        return row

    def _live(self, state, claim, package=None):
        row = next((r for r in state["claims"] if r["claim"] == claim), None)
        require(row is not None, "missing", "claim does not exist or was replaced")
        require(
            row["expires"] > self.clock(), "expired", "claim expired; claim it again"
        )
        if package is not None:
            require(
                row["package"] == package
                and package in self.workspace.packages
                and row["path"] == self.workspace.packages[package]["path"],
                "conflict",
                f"claim does not cover {package}",
            )
        return row

    def require_claim(self, claim, package):
        self._live(self._state(), claim, package)

    def renew(self, claim, ttl):
        with self._locked():
            state = self._state()
            row = self._live(state, claim)
            row["expires"] = self._expiry(ttl)
            self._save(state)
        return row

    def release(self, claim):
        with self._locked():
            state = self._state()
            row = self._live(state, claim)
            state["claims"].remove(row)
            self._save(state)
        return {"released": row["package"]}

    def claims(self):
        rows = self._state()["claims"]
        return {
            "advisory": True,
            "claims": [
                {key: row[key] for key in ("agent", "expires", "package", "path")}
                | {"live": row["expires"] > self.clock()}
                for row in rows
            ],
        }

    # Checkpoints

    @contextmanager
    def _work(self):
        with tempfile.TemporaryDirectory(prefix="work-", dir=self.root) as work:
            yield Path(work)

    def load(self, identity):
        """Authenticate a complete checkpoint by its exact content ID."""
        require(
            type(identity) is str and DIGEST.fullmatch(identity),
            "invalid",
            f"invalid checkpoint ID: {identity!r}",
        )
        base = f"checkpoints/{identity[7:]}"
        raw = read_file(self.root, f"{base}/checkpoint.json", closure.MAX_CONFIG)
        require(sha256(raw) == identity, "mutated", f"checkpoint changed: {identity}")
        record = closure.parse_json(raw, "checkpoint")
        require(
            type(record) is dict and record.get("schema") == CHECKPOINT_SCHEMA,
            "mutated",
            "unknown checkpoint schema",
        )
        subjects = {}
        for index, row in enumerate(record["packages"]):
            subject = read_file(
                self.root, f"{base}/{index}.subject.json", closure.MAX_SUBJECT
            )
            require(
                sha256(subject) == row["sha256"]
                and closure.facts(subject)[0] == row["facts"],
                "mutated",
                f"checkpoint package changed: {row['facts']['package']}",
            )
            subjects[row["facts"]["package"]] = subject
        edges = {
            row["facts"]["package"]: row["facts"]["dependencies"]
            for row in record["packages"]
        }
        require(
            closure.reachable([record["package"]], edges) == subjects.keys(),
            "mutated",
            "checkpoint closure contains an unreachable package",
        )
        return record, subjects

    def _merge(self, identities):
        """Combine checkpoints and refuse two selections of one package."""
        require(
            len(set(identities)) == len(identities), "invalid", "duplicate checkpoint"
        )
        roots, merged = {}, {}
        for identity in identities:
            record, subjects = self.load(identity)
            require(
                record["package"] not in roots,
                "conflict",
                f"two checkpoints publish {record['package']}",
            )
            roots[record["package"]] = (identity, record)
            for name, raw in subjects.items():
                require(
                    merged.setdefault(name, raw) == raw,
                    "conflict",
                    f"checkpoints disagree on transitive package {name}",
                )
        require(
            len(merged) <= closure.MAX_PACKAGES,
            "limit",
            f"closure exceeds {closure.MAX_PACKAGES} packages",
        )
        return roots, merged

    def publish(self, package, claim, dependencies, compiler):
        workspace = self.workspace
        row = workspace.row(package, library=True)
        self.require_claim(claim, package)
        source = workspace.path(package, row["source"])
        live = read_file(workspace.root, source)
        roots, subjects = self._merge(dependencies)
        require(
            roots.keys() == row["dependencies"].keys(),
            "missing",
            "pass exactly one checkpoint for each declared dependency: "
            + (", ".join(sorted(row["dependencies"])) or "none"),
        )
        require(package not in subjects, "conflict", "dependency cycle")
        with self._work() as work:
            (work / "package.spx").write_bytes(live)
            raw = compiler.run(
                work,
                "package",
                "subject",
                "package.spx",
                "--version",
                row["version"],
            ).stdout
            raw = closure.declare(raw, row["dependencies"])
            identity = closure.facts(raw)[0]
            require(
                identity["package"] == package,
                "invalid",
                f"source declares module {identity['package']}, not {package}",
            )
            require(
                not identity["capabilities"],
                "unsupported",
                "checkpoints support packages without capabilities",
            )
            subjects[package] = raw
            require(
                len(subjects) <= closure.MAX_PACKAGES,
                "limit",
                f"closure exceeds {closure.MAX_PACKAGES} packages",
            )
            closure.probe(compiler, work / "probe", package, row["version"], subjects)
            compiler.unchanged()
            names = sorted(subjects)
            record = encode(
                {
                    "schema": CHECKPOINT_SCHEMA,
                    "package": package,
                    "version": row["version"],
                    "source_sha256": sha256(live),
                    "compiler_sha256": compiler.digest,
                    "packages": [
                        {
                            "sha256": sha256(subjects[name]),
                            "facts": closure.facts(subjects[name])[0],
                        }
                        for name in names
                    ],
                }
            )
            checkpoint = sha256(record)
            staged = work / "checkpoint"
            staged.mkdir(mode=0o700)
            files = {"checkpoint.json": record} | {
                f"{index}.subject.json": subjects[name]
                for index, name in enumerate(names)
            }
            for name, content in files.items():
                with (staged / name).open("xb") as stream:
                    stream.write(content)
                    stream.flush()
                    os.fchmod(stream.fileno(), 0o400)
                    inbox._sync(stream.fileno())
            self._sync_directory(staged)
            with self._locked():
                self.require_claim(claim, package)
                require(
                    read_file(workspace.root, source) == live
                    and closure.Workspace(workspace.root).packages
                    == workspace.packages,
                    "stale",
                    "package source or workspace changed during publication",
                )
                target = self.root / "checkpoints" / checkpoint[7:]
                created = not target.exists()
                if created:
                    os.rename(staged, target)
                    self._sync_directory(target.parent)
            self.load(checkpoint)
        return {"checkpoint": checkpoint, "created": created, "packages": names}

    # Consumers

    def _candidate(self, compiler, root, project, subjects):
        """Check the project in isolation, using store bytes for every package."""
        closure.write_tree(
            root,
            project.files
            | {path: subjects[name] for name, path in project.rows.items()},
        )
        return compiler.run(root, "check", "semaprax.toml", codes=None)

    @staticmethod
    def _matches(project, roots, subjects):
        return (
            project.rows.keys() == subjects.keys()
            and roots.keys() <= project.direct <= subjects.keys()
        )

    def _pinned(self, name):
        project = Project(self.workspace, name)
        identities = project.pin()
        require(identities is not None, "missing", f"{name} has no checkpoint pin")
        roots, subjects = self._merge(identities)
        require(
            self._matches(project, roots, subjects),
            "stale",
            "manifest dependencies differ from the pinned closure",
        )
        for package, raw in subjects.items():
            require(
                project.vendored(package) == raw,
                "mutated",
                f"vendored package differs from its checkpoint: {project.rows[package]}",
            )
        return project, roots, subjects

    def execute(self, name, compiler, run):
        project, roots, subjects = self._pinned(name)
        with self._work() as work:
            result = self._candidate(compiler, work, project, subjects)
            if result.returncode == 0 and run:
                result = compiler.run(work, "run", "semaprax.toml", codes=None)
        compiler.unchanged()
        return {
            "exit_code": result.returncode,
            "checkpoints": sorted(identity for identity, _ in roots.values()),
            "stdout": result.stdout.decode("utf-8", "replace"),
            "stderr": result.stderr.decode("utf-8", "replace"),
        }

    def status(self, name):
        """Report live drift without using live bytes for resolution."""
        _, roots, subjects = self._pinned(name)
        rows = []
        for package, (identity, record) in sorted(roots.items()):
            live = "unregistered"
            row = self.workspace.packages.get(package, {})
            if "source" in row:
                try:
                    source = self.workspace.path(package, row["source"])
                    raw = read_file(self.workspace.root, source)
                    same = sha256(raw) == record["source_sha256"]
                    live = "same" if same else "changed"
                except Refusal as error:
                    live = error.code
            rows.append(
                {"package": package, "checkpoint": identity, "live_source": live}
            )
        return {"project": name, "pins": rows, "closure": sorted(subjects)}

    def refresh(self, name, identities, compiler, claim=None, apply=None, first=False):
        """Compare pins, then apply only the exact plan that was reviewed."""
        project = Project(self.workspace, name)
        old = project.pin()
        if first:
            require(old is None, "exists", "project is pinned; use refresh")
        else:
            require(old is not None, "missing", "project is not pinned; use pin")
        identities = sorted(identities)
        before_roots, before = self._merge(old or [])
        roots, after = self._merge(identities)
        with self._work() as work:
            changes = closure.compare(
                compiler, work, before, after, before_roots.keys() | roots.keys()
            )
            detail = None
            if not self._matches(project, roots, after):
                candidate = "manifest-update-required"
            else:
                result = self._candidate(compiler, work / "candidate", project, after)
                candidate = "rejected" if result.returncode else "checked"
                detail = result.stderr[:4000].decode("utf-8", "replace") or None
        compiler.unchanged()
        plan = {
            "schema": REFRESH_SCHEMA,
            "project": name,
            "project_sha256": project.digest(),
            "compiler_sha256": compiler.digest,
            "before": old,
            "after": identities,
            "required_packages": sorted(after),
            "required_roots": sorted(roots),
            "changes": changes,
            "candidate": candidate,
        }
        digest = sha256(encode(plan))
        output = {"plan": digest, "applied": False, **plan, "diagnostics": detail}
        if apply is None and not first:
            return output
        require(
            first or apply == digest,
            "stale",
            "refresh plan changed; review the new plan",
        )
        require(
            candidate == "checked",
            "rejected",
            f"candidate is {candidate}; required packages: {', '.join(sorted(after))}\n"
            + (detail or ""),
        )
        with self._locked():
            self.require_claim(claim, name)
            again = Project(self.workspace, name)
            require(
                again.files == project.files and again.pin() == old,
                "stale",
                "project changed during refresh",
            )
            for package, raw in after.items():
                require(
                    again.vendored(package) in (None, before.get(package), raw),
                    "mutated",
                    f"refusing to replace modified file: {again.rows[package]}",
                )
            # The pin moves last. An interrupted refresh fails verification
            # and the same reviewed plan can finish it.
            for package, raw in sorted(after.items()):
                self._write_project(again, again.rows[package], raw)
            pin = encode({"schema": PIN_SCHEMA, "checkpoints": identities}) + b"\n"
            self._write_project(again, PIN, pin)
        self._pinned(name)
        lock = self.workspace.path(name, "semaprax.lock")
        return output | {
            "applied": True,
            "project_lock_needs_regeneration": (self.workspace.root / lock).exists(),
        }

    def _write_project(self, project, rel, raw):
        full = project.workspace.path(project.name, rel)
        path = closure.locate(project.workspace.root, full)
        path.parent.mkdir(parents=True, exist_ok=True)
        self._replace(path, raw)


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--store", required=True, help="absolute private directory")
    commands = parser.add_subparsers(dest="command", required=True)

    def command(name, text, *options):
        sub = commands.add_parser(name, help=text, allow_abbrev=False)
        for option in options:
            sub.add_argument(option, required=True)
        return sub

    command("init", "initialize an empty store", "--workspace")
    for name, options in (
        ("claim", ("--package", "--agent")),
        ("renew", ("--claim",)),
    ):
        sub = command(name, f"{name} an advisory package claim", *options)
        sub.add_argument("--ttl", type=int, default=1800, help="seconds")
    command("release", "release a live claim", "--claim")
    command("claims", "list claims")
    sub = command("publish", "check and store a package", "--package", "--claim", "--compiler")
    sub.add_argument("--dependency", action="append", default=[], metavar="ID")
    sub = command("pin", "pin an unpinned consumer", "--project", "--claim", "--compiler")
    sub.add_argument("--checkpoint", action="append", required=True, metavar="ID")
    sub = command("refresh", "review or apply new pins", "--project", "--compiler")
    sub.add_argument("--checkpoint", action="append", required=True, metavar="ID")
    sub.add_argument("--apply", metavar="PLAN")
    sub.add_argument("--claim")
    command("status", "verify pins and report live drift", "--project")
    command("check", "check a pinned consumer", "--project", "--compiler")
    command("run", "check and run a pinned consumer", "--project", "--compiler")
    command("git-plan", "show a package's staged changes", "--package")
    sub = command("git-stage", "stage one package", "--package", "--claim")
    sub.add_argument("--allow-git-index", action="store_true")
    sub = command(
        "git-commit", "commit a reviewed plan", "--package", "--claim", "--expect", "--message"
    )
    sub.add_argument("--allow-git-commit", action="store_true")
    return parser


def _run(args):
    store = Store(args.store)
    name = args.command
    if name == "init":
        return store.init(args.workspace)
    if name == "claim":
        return store.claim(args.package, args.agent, args.ttl)
    if name == "renew":
        return store.renew(args.claim, args.ttl)
    if name == "release":
        return store.release(args.claim)
    if name == "claims":
        return store.claims()
    if name == "status":
        return store.status(args.project)
    if name.startswith("git-"):
        git = PackageGit(store.workspace, args.package)
        if name == "git-plan":
            return git.plan()
        with store._locked():
            def recheck():
                store.require_claim(args.claim, args.package)
            recheck()
            if name == "git-stage":
                return git.stage(args.allow_git_index)
            with store._work() as work:
                return git.commit(args.allow_git_commit, args.expect, args.message, work, recheck)
    compiler = closure.Compiler(args.compiler)
    if name == "publish":
        return store.publish(args.package, args.claim, args.dependency, compiler)
    if name in ("check", "run"):
        return store.execute(args.project, compiler, run=name == "run")
    if name == "pin":
        return store.refresh(
            args.project, args.checkpoint, compiler, claim=args.claim, first=True
        )
    return store.refresh(
        args.project, args.checkpoint, compiler, claim=args.claim, apply=args.apply
    )


def main(argv=None):
    args = _parser().parse_args(argv)
    try:
        result = _run(args)
    except Refusal as error:
        print(f"error[{error.code}]: {error}", file=sys.stderr)
        return 2
    except OSError as error:
        print(f"error[io]: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, indent=2, sort_keys=True))
    return 1 if result.get("exit_code") else 0


if __name__ == "__main__":
    raise SystemExit(main())
