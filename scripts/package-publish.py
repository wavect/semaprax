#!/usr/bin/env python3
"""Publish checked source packages into a local, namespace-authorized store.

This host script makes no network requests and creates no signature. The
compiler checks every release, and `snapshot` emits an ordinary pinned source
catalog for `semaprax package install`.
See docs/PACKAGE-PUBLISH-V1.md for the authority and its limits.
"""

import argparse
import contextlib
import fcntl
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent / "package_proposals"))
from asset_source import render_assets  # noqa: E402
from assets import read_assets  # noqa: E402
from entry_proof import entry_receipt, validate_entry_proof  # noqa: E402
from publication_checks import run_checks, validate_checks  # noqa: E402
from publication_proof import proof_receipt, validate_proof  # noqa: E402
from snapshot import snapshot as snapshot_tree  # noqa: E402

AUTHORITY = "semaprax.package-authority.v1"
GRANT = "semaprax.package-grant.v1"
RELEASE = "semaprax.package-release.v1"
REVOCATION = "semaprax.package-revocation.v1"
PROJECT_REVIEW = "semaprax.package-project-review.v1"
PROJECT_SUBJECT = "semaprax.offline-semantic-package-subject.v5"
TRANSITIVE_SUBJECT = "semaprax.offline-semantic-package-subject.v6"
PROJECT_SCHEMAS = (PROJECT_SUBJECT, TRANSITIVE_SUBJECT)
MAX_SOURCE = 4 * 1024 * 1024
MAX_SUBJECT = 16 * 1024 * 1024
MAX_RECORD = 64 * 1024
MAX_RELEASES = 64
QUALITY_TARGETS = ("wasm", "native")
QUALITY_DECISIONS = ("pass", "warn", "refuse", "unavailable")
NAME = re.compile(r"[a-z][a-z0-9_-]*(?:\.[a-z0-9_-]+)*")
VERSION = re.compile(r"(?:0|[1-9][0-9]{0,9})(?:\.(?:0|[1-9][0-9]{0,9})){2}")
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")


class Refused(Exception):
    """An expected refusal, reported without a traceback."""


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def encoded(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def read_regular(path, limit, private=False):
    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(descriptor, "rb") as stream:
        info = os.fstat(stream.fileno())
        if not stat.S_ISREG(info.st_mode):
            raise Refused(f"not a regular file: {path}")
        if private and (info.st_uid != os.geteuid() or info.st_mode & 0o077 or info.st_nlink != 1):
            raise Refused("credential file must be owned by you with mode 0600")
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise Refused(f"input exceeds {limit} bytes: {path}")
    return data


def check_name(name):
    if (
        not NAME.fullmatch(name)
        or len(name) > 128
        or name.split(".")[0] == "std"
        or name[-1] in "-_"
    ):
        raise Refused(f"invalid or reserved package name: {name}")
    return name


def check_version(version):
    if not VERSION.fullmatch(version) or any(
        int(part) > 0xFFFFFFFF for part in version.split(".")
    ):
        raise Refused("version must be canonical X.Y.Z")
    return version


def within(package, namespace):
    return package == namespace or package.startswith(namespace + ".")


def sync_directory(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def write_once(path, data):
    """Publish a complete file without replacing an existing entry."""
    if os.path.lexists(path):
        if read_regular(path, len(data)) != data:
            raise Refused(f"immutable entry differs: {path.name}")
        return
    descriptor, temporary = tempfile.mkstemp(prefix=".semaprax-stage-", dir=path.parent)
    try:
        with os.fdopen(descriptor, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        try:
            os.link(temporary, path, follow_symlinks=False)
        except FileExistsError:
            if read_regular(path, len(data)) != data:
                raise Refused(f"immutable entry differs: {path.name}")
        sync_directory(path.parent)
    finally:
        os.unlink(temporary)


def replace_record(path, data):
    """Replace one mutable record. Readers see the old or the new bytes."""
    descriptor, temporary = tempfile.mkstemp(prefix=".semaprax-stage-", dir=path.parent)
    try:
        with os.fdopen(descriptor, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
    except BaseException:
        with contextlib.suppress(FileNotFoundError):
            os.unlink(temporary)
        raise
    sync_directory(path.parent)


def authority_bytes(namespaces):
    """Encode grants, refusing a record that the store could not read back."""
    data = encoded({"schema": AUTHORITY, "namespaces": namespaces})
    if len(data) > MAX_RECORD:
        raise Refused("too many namespace grants for one store")
    return data


def run_compiler(compiler, work, *args):
    environment = {"PATH": os.environ.get("PATH", ""), "TMPDIR": str(work)}
    result = subprocess.run(
        [str(compiler), *map(str, args)],
        cwd=work,
        env=environment,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=300,
    )
    if result.returncode != 0:
        detail = (result.stderr or result.stdout).decode(errors="replace")[:4096]
        raise Refused(f"compiler refused `{' '.join(map(str, args[:2]))}`:\n{detail}")
    return result.stdout


def compiler_path(value):
    path = Path(value)
    if not path.is_absolute() or not path.is_file():
        raise argparse.ArgumentTypeError("select an absolute compiler path")
    return path


class Store:
    def __init__(self, path):
        requested = Path(path)
        info = os.lstat(requested)
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o022:
            raise Refused("store must be a user-owned directory, not a link")
        self.root = requested.resolve(strict=True)
        info = os.stat(self.root)
        if info.st_uid != os.geteuid() or info.st_mode & 0o022:
            raise Refused("store must be user-owned and not writable by others")
        self.releases = self.root / "releases"
        self.objects = self.root / "objects"
        self.revocations = self.root / "revocations"
        for directory in (self.releases, self.objects, self.revocations):
            info = os.lstat(directory)
            if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o022:
                raise Refused("store subdirectories must be owned and not writable by others")
        self.presented = None
        self.authority = self.load_authority()

    def load_authority(self):
        authority = self.record(self.root / "authority.json", AUTHORITY)
        namespaces = authority.get("namespaces")
        if set(authority) != {"schema", "namespaces"} or not isinstance(namespaces, dict) or not namespaces:
            raise Refused("invalid namespace authority")
        for namespace, granted in namespaces.items():
            check_name(namespace)
            if not isinstance(granted, str) or not DIGEST.fullmatch(granted):
                raise Refused("invalid namespace authority")
        names = list(namespaces)
        if any(within(a, b) or within(b, a) for i, a in enumerate(names) for b in names[:i]):
            raise Refused("namespace grants overlap")
        return authority

    @staticmethod
    def record(path, schema):
        data = read_regular(path, MAX_RECORD)
        value = json.loads(data)
        if not isinstance(value, dict) or value.get("schema") != schema or encoded(value) != data:
            raise Refused(f"unexpected record schema: {path.name}")
        return value

    @contextlib.contextmanager
    def locked(self):
        flags = os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW
        descriptor = os.open(self.root / "lock", flags, 0o600)
        try:
            info = os.fstat(descriptor)
            if not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077 or info.st_nlink != 1:
                raise Refused("store lock must be a private regular file")
            fcntl.flock(descriptor, fcntl.LOCK_EX)
            # An operator can have changed a grant since this store was opened.
            self.authority = self.load_authority()
            yield
        finally:
            os.close(descriptor)

    def authorize(self, package, token_file):
        token = read_regular(token_file, 4096, private=True)
        if len(token) < 32:
            raise Refused("credential must contain at least 32 bytes")
        presented = digest(token)
        for namespace, granted in self.authority["namespaces"].items():
            if within(package, namespace) and hmac.compare_digest(granted, presented):
                self.presented = presented
                return namespace
        raise Refused(f"credential does not authorize package {package}")

    def confirm(self, namespace):
        """Check the presented credential again. Call this with the store locked."""
        granted = self.authority["namespaces"].get(namespace)
        if granted is None or self.presented is None or not hmac.compare_digest(granted, self.presented):
            raise Refused(f"credential for namespace {namespace} was replaced")

    def release(self, name):
        path = self.releases / name
        if not os.path.lexists(path):
            return None
        value = self.record(path, RELEASE)
        # A proof supplements the generated checks in the same record.
        if set(value) - {"checks", "proof", "entry_proof"} != {"schema", "package", "version", "namespace", "source", "subject", "compiler"}:
            raise Refused("invalid release record")
        if "entry_proof" in value:
            if "checks" in value or "proof" in value:
                raise Refused("incompatible release evidence")
            validate_entry_proof(value["entry_proof"], Refused)
        if "checks" in value:
            validate_checks(value["checks"], Refused)
        if "proof" in value:
            if "checks" not in value:
                raise Refused("proof without required publication checks")
            validate_proof(value["proof"], Refused)
        package = check_name(value["package"])
        version = check_version(value["version"])
        if f"{package}@{version}.json" != name or value["namespace"] not in self.authority["namespaces"] or not within(package, value["namespace"]):
            raise Refused("release record does not match its authority or name")
        if any(not isinstance(value[k], str) or not DIGEST.fullmatch(value[k]) for k in ("source", "subject", "compiler")):
            raise Refused("invalid release digest")
        return value

    def revoked(self, name):
        path = self.revocations / name
        if not os.path.lexists(path):
            return None
        value = self.record(path, REVOCATION)
        if set(value) != {"schema", "package", "version", "subject", "reason"}:
            raise Refused("invalid revocation record")
        release = self.release(name)
        if release is None or any(value[k] != release[k] for k in ("package", "version", "subject")):
            raise Refused("revocation does not match release")
        if not isinstance(value["reason"], str) or not 1 <= len(value["reason"]) <= 512 or not value["reason"].isprintable():
            raise Refused("invalid revocation reason")
        return value

    def subject(self, release):
        data = read_regular(
            self.objects / (release["subject"][7:] + ".json"), MAX_SUBJECT
        )
        if digest(data) != release["subject"]:
            raise Refused("stored package bytes changed")
        subject = json.loads(data)
        payload = subject.get("payload") if isinstance(subject, dict) else None
        if not isinstance(payload, dict) or any(payload.get(k) != release[k] for k in ("package", "version")):
            raise Refused("stored package coordinate differs from release")
        return data

    def settled(self, name, source):
        """The release holding a coordinate, or None if it is free."""
        coordinate = name.removesuffix(".json")
        if self.revoked(name):
            raise Refused(f"{coordinate} is revoked. Publish a new version")
        release = self.release(name)
        if release is None:
            return None
        if release["source"] != source:
            raise Refused(f"{coordinate} is immutable and holds other source")
        self.pinned(self.subject(release))
        return release

    def pinned(self, data, revoked=None):
        """Exact objects a Project subject was built with. All must be live.

        Call this with the store locked. Other subject schemas pin no inputs.
        Given a `revoked` list, collect revoked coordinates there instead of
        refusing them. Every other check still applies to those inputs.
        """
        subject = json.loads(data)
        if subject["schema"] not in PROJECT_SCHEMAS:
            return []
        payload = subject["payload"]
        # Both schemas carry the complete selection. Walk it once under
        # the lock, including shared inputs and indirect revocations.
        transitive = subject["schema"] == TRANSITIVE_SUBJECT
        fields = {"package", "version", "sha256"}
        if transitive:
            fields.add("requires")
        if not 1 <= len(payload["inputs"]) <= 3:
            raise Refused("expected one to three pinned inputs")
        required = [row["package"] for row in payload["dependencies"]]
        objects, names = [], set()
        for row in payload["inputs"]:
            if set(row) != fields:
                raise Refused("invalid pinned input")
            package, version = check_name(row["package"]), check_version(row["version"])
            coordinate = f"{package}@{version}"
            if package in names:
                raise Refused(f"pinned input is repeated: {package}")
            names.add(package)
            release = self.release(coordinate + ".json")
            if release is None:
                raise Refused(f"pinned input {coordinate} is not published in this store")
            if self.revoked(coordinate + ".json"):
                if revoked is None:
                    raise Refused(f"pinned input {coordinate} is revoked")
                revoked.append(coordinate)
            if release["subject"] != row["sha256"]:
                raise Refused(f"pinned input {coordinate} differs from the published release")
            pinned = self.subject(release)
            if transitive:
                dependencies = json.loads(pinned)["payload"]["dependencies"]
                if row["requires"] != sorted(dep["package"] for dep in dependencies):
                    raise Refused(f"pinned edges differ from the published release {coordinate}")
                required.extend(row["requires"])
            objects.append(pinned)
        for dependency in required:
            if dependency not in names:
                raise Refused(f"dependency {dependency} has no pinned input")
        return objects


def initialize(args):
    namespaces = {}
    for grant in args.grant:
        namespace, _, granted = grant.partition("=")
        check_name(namespace)
        if not DIGEST.fullmatch(granted):
            raise Refused("expected --grant NAMESPACE=sha256:DIGEST")
        if any(within(namespace, n) or within(n, namespace) for n in namespaces):
            raise Refused("namespace grants overlap")
        namespaces[namespace] = granted
    data = authority_bytes(namespaces)
    root = Path(args.store)
    root.mkdir(mode=0o700)
    for name in ("objects", "releases", "revocations"):
        (root / name).mkdir(mode=0o700)
    write_once(root / "authority.json", data)
    return {"schema": AUTHORITY, "namespaces": sorted(namespaces)}


def grant(args):
    """Add a namespace, or replace the exact credential digest it holds now.

    Like init, this relies on write access to the store, not on a credential.
    """
    namespace = check_name(args.namespace)
    for value in (args.digest, args.replaces):
        if value is not None and not DIGEST.fullmatch(value):
            raise Refused("expected sha256:DIGEST")
    store = Store(args.store)
    with store.locked():
        namespaces = dict(store.authority["namespaces"])
        current = namespaces.get(namespace)
        receipt = {"schema": GRANT, "namespace": namespace, "digest": args.digest}
        if current == args.digest:
            return {**receipt, "status": "already-granted"}
        if current is None:
            if args.replaces is not None:
                raise Refused(f"namespace {namespace} has no grant to replace")
            if any(within(namespace, n) or within(n, namespace) for n in namespaces):
                raise Refused("namespace grants overlap")
        elif args.replaces is None:
            raise Refused(f"namespace {namespace} is already granted. Name its digest with --replaces")
        elif current != args.replaces:
            raise Refused(f"namespace {namespace} holds another digest than --replaces")
        namespaces[namespace] = args.digest
        replace_record(store.root / "authority.json", authority_bytes(namespaces))
    return {**receipt, "status": "granted" if current is None else "replaced"}


def checked_subject(compiler, source, package, version, require_properties, solver, compiler_digest):
    """Use one held source for tests, optional proof and the installable subject."""
    checks = proof = None
    with tempfile.TemporaryDirectory(prefix="semaprax-publish-") as temporary:
        work = Path(temporary).resolve(strict=True)
        # A fixed relative name keeps the subject independent of author paths.
        (work / "package.spx").write_bytes(source)
        if require_properties:
            # This runs the named tests and the generated postcondition checks.
            checks, postconditions = run_checks(compiler, work, run_compiler, Refused, source)
        else:
            # A file without a test or law fails here too.
            run_compiler(compiler, work, "test", "package.spx")
        subject = run_compiler(
            compiler, work, "package", "subject", "package.spx", "--version", version
        )
        if len(subject) > MAX_SUBJECT:
            raise Refused("package subject is too large")
        if (work / "package.spx").read_bytes() != source:
            raise Refused("checked source changed")
        if solver:
            # Package subjects ship canonical text. Do not prove another spelling
            # and assume it is equivalent to the bytes an installer receives.
            shipped = json.loads(subject)["payload"]["report"]["payload"]["source"]
            if shipped["text"].encode() != source:
                raise Refused("proof requires canonical package source. Run semaprax fmt first")
            if not postconditions or not all(postconditions.values()):
                raise Refused("proof requires an ensures clause on every function")
            python_digest = compiler_hash(solver)
            raw = run_compiler(
                compiler, work, "verify", "--contracts", "package.spx",
                "--solver", solver, "--scratch", work, "--full",
            )
            proof = proof_receipt(
                raw, digest(source), compiler_digest, python_digest, postconditions, Refused
            )
            if json.loads(raw)["analysis"]["input"]["revision"] != shipped["revision"]:
                raise Refused("proved revision differs from package subject")
            if read_regular(work / "package.spx", MAX_SOURCE) != source:
                raise Refused("checked source changed")
        (work / "subject.json").write_bytes(subject)
        # A one-entry catalog replays the subject and states its coordinate.
        run_compiler(
            compiler, work, "package", "catalog", "--out", work / "probe",
            "--issued", "0", "--expires", "1", "subject.json",
        )  # fmt: skip
        [entry] = json.loads((work / "probe/index.json").read_bytes())["packages"]
    if (entry["package"], entry["version"]) != (package, version):
        raise Refused(
            f"source declares module {entry['package']}, requested package {package}"
        )
    if entry["digest"] != digest(subject):
        raise Refused("compiler catalog holds different package bytes")
    return subject, checks, proof


def settled_checks(existing, compiler_digest):
    """Accept a published release only as evidence of the same required run."""
    coordinate = f"{existing['package']}@{existing['version']}"
    if "checks" not in existing:
        raise Refused(
            f"{coordinate} was published without required properties. Publish a new version"
        )
    if existing["compiler"] != compiler_digest:
        raise Refused(
            f"{coordinate} was checked by another compiler. "
            "Retry with that compiler or publish a new version"
        )


def compiler_hash(path):
    # A local debug compiler can be hundreds of MiB. Keep only a chunk.
    sha = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(chunk)
    return "sha256:" + sha.hexdigest()


def render_quality(report):
    """Quote source-controlled names and diagnostics before terminal output."""
    def place(span):
        return f"{span['line']}:{span['column']}" if span else "unknown location"

    projection = report["projection"]
    lines = [
        f"{report['decision']}  {json.dumps(report['package']['name'])}  {report['target']}",
        f"source {report['source_sha256']}",
        f"projection {projection['status']} ({projection['reason']}), emitter {report['emitter']}",
    ]
    for code, count in sorted(report["groups"].items()):
        lines.append(f"{count} x {code}")
    for path in report["first_blockers"]:
        lines.append("  " + " -> ".join(map(json.dumps, path)))
    for row in report["blockers"]:
        lines.append(
            f"{row['code']} {place(row['location'])} {json.dumps(row['id'])} "
            f"{json.dumps(row['message'])}"
        )
    for site in report["warnings"]:
        lines.append(
            f"possible growing copy at {place(site['location'])} in "
            f"{json.dumps(site['function'])} ({site['kind']}, {json.dumps(site['name'])})"
        )
    if report["warnings"]:
        lines.append("Repeated prepends may copy a growing prefix. Append only if order permits.")
    for key in ("blockers", "paths", "warnings"):
        if omitted := report["omitted_" + key]:
            lines.append(f"{omitted} {key} omitted")
    if count := report["package"]["exports_unproven"]:
        lines.append(f"{count} exports unproven")
    lines.append("Static inspection only. No package code ran.")
    return "\n".join(lines)


def inspect_quality(compiler, source, target):
    """Run only the static command on an isolated copy of the held bytes."""
    before = compiler_hash(compiler)
    with tempfile.TemporaryDirectory(prefix="semaprax-quality-") as temporary:
        work = Path(temporary).resolve(strict=True)
        path = work / "package.spx"
        path.write_bytes(source)
        report = json.loads(run_compiler(
            compiler, work, "package", "quality", path.name, "--target", target, "--json"
        ))
        if path.read_bytes() != source or before != compiler_hash(compiler):
            raise Refused("compiler or source changed during package quality inspection")
    if (
        not isinstance(report, dict)
        or report.get("schema") != "semaprax.package-quality.v1"
        or report.get("target") != target
        or report.get("source_sha256") != digest(source)
        or report.get("decision") not in QUALITY_DECISIONS
        or report.get("execution") != "unobserved"
    ):
        raise Refused("invalid or mismatched package quality report")
    return report, render_quality(report), before


def quality(args):
    """Report on source without a store, a credential or running its code."""
    source = read_regular(args.source, MAX_SOURCE)
    report, text, _ = inspect_quality(args.compiler, source, args.target)
    return report if args.json else text


def publish(args):
    store = Store(args.store)
    package, version = check_name(args.package), check_version(args.version)
    name = f"{package}@{version}.json"
    namespace = store.authorize(package, args.token_file)
    assets = None
    if args.command == "publish-assets":
        assets = read_assets(Path(args.project))
        source = render_assets(package, assets)
        if len(source) > MAX_SOURCE:
            raise Refused("generated asset library is too large")
    else:
        source = read_regular(args.source, MAX_SOURCE)
    inspected_by = None
    if args.quality_target is not None:
        # This precedes the store lock, so a refusal creates no store entry.
        report, text, inspected_by = inspect_quality(
            args.compiler, source, args.quality_target
        )
        if report["decision"] != "pass":
            raise Refused(
                f"package quality for {args.quality_target}: {report['decision']}\n"
                + text.rstrip()[:4096]
            )

    with store.locked():
        existing = store.settled(name, digest(source))
    solver = args.require_proof
    required = args.require_properties or solver is not None
    if existing:
        if solver and "proof" not in existing:
            raise Refused("published without required proof. Publish a new version")
        if not solver:
            if required:
                settled_checks(existing, compiler_hash(args.compiler))
            return {**existing, "status": "already-published"}
    compiler_digest = compiler_hash(args.compiler)
    if inspected_by is not None and compiler_digest != inspected_by:
        raise Refused("compiler changed after package quality inspection")
    subject, checks, proof = checked_subject(
        args.compiler, source, package, version, required, solver, compiler_digest
    )
    if assets is not None:
        report = json.loads(subject)["payload"]["report"]["payload"]
        targets = {row["target"]: row["status"] for row in report["targets"]}
        if targets != {"native64": "available", "wasm32": "available"}:
            raise Refused("asset package exceeds a target projection or is unsupported")
        canonical = report["source"]["text"]
        for key, data in assets.items():
            binding = "sha256_" + hashlib.sha256(data).hexdigest()
            if f'@id("{package}.asset_{key}_len")' not in canonical or f"let {binding} = {len(data)};" not in canonical:
                raise Refused("compiler did not retain the asset inventory")
        if read_assets(Path(args.project)) != assets:
            raise Refused("asset inputs changed during verification")
    if not required and compiler_hash(args.compiler) != compiler_digest:
        raise Refused("compiler changed during verification")
    release = {
        "schema": RELEASE,
        "package": package,
        "version": version,
        "namespace": namespace,
        "source": digest(source),
        "subject": digest(subject),
        "compiler": compiler_digest,
    }
    if checks is not None:
        release["checks"] = checks
    if proof is not None:
        release["proof"] = proof
    with store.locked():
        store.confirm(namespace)
        # Another publisher can have finished while the compiler ran.
        existing = store.settled(name, digest(source))
        if required:
            # Waiting for the lock can take long, so look at both inputs again.
            if read_regular(args.source, MAX_SOURCE) != source:
                raise Refused("source changed during verification")
            if compiler_hash(args.compiler) != compiler_digest:
                raise Refused("compiler changed during verification")
            if solver and compiler_hash(solver) != proof["python"]:
                raise Refused("proof interpreter changed during verification")
            if existing:
                settled_checks(existing, compiler_digest)
                if solver and existing != release:
                    raise Refused("existing release differs from fresh proof or required checks")
        if existing:
            return {**existing, "status": "already-published"}
        write_once(store.objects / (digest(subject)[7:] + ".json"), subject)
        # This rename is the commit. An object without a record is inert.
        write_once(store.releases / name, encoded(release))
    return {**release, "status": "published"}


def check_project_tests(report):
    """Require at least one named test and a pass from every reported row."""
    schema = report.get("schema") if isinstance(report, dict) else None
    if schema == "semaprax.project-execution.v1":
        tests = report["cases"]
        passed = report["role"] == "test" and all(
            row["outcome"].get("kind") == "returned" and row["outcome"].get("value") == "0"
            for row in (report, *tests)
        )
    elif schema == "semaprax.declared-input-tests.v1":
        tests = report["tests"]
        passed = report["passed"] is True and all(row["passed"] is True for row in tests)
    else:
        raise Refused("compiler returned an unknown test report")
    if not tests or (schema == "semaprax.declared-input-tests.v1" and
                     not any(row.get("name", "").startswith("test_") for row in tests)):
        raise Refused("project declares no named test")
    if not passed:
        raise Refused("project tests did not pass")


def checked_project(store, compiler, work, package, version):
    """Verify the lock, run the tests and build a subject from work/project."""
    run_compiler(compiler, work, "lock", "project", "--verify")
    tests = run_compiler(compiler, work, "test", "project", "--json")
    check_project_tests(json.loads(tests))
    subject = run_compiler(compiler, work, "package", "subject", "--project", "project")
    if len(subject) > MAX_SUBJECT:
        raise Refused("package subject is too large")
    value = json.loads(subject)
    if value["schema"] not in PROJECT_SCHEMAS:
        raise Refused("compiler returned an unexpected project subject")
    payload = value["payload"]
    if (payload["package"], payload["version"]) != (package, version):
        raise Refused(
            f"project declares {payload['package']}@{payload['version']}, "
            f"requested {package}@{version}"
        )
    with store.locked():
        objects = [subject, *store.pinned(subject)]
    files = []
    for index, data in enumerate(objects):
        files.append(f"{index}.json")
        (work / files[-1]).write_bytes(data)
    # The compiler replays the subject beside the exact inputs it pins.
    run_compiler(
        compiler, work, "package", "catalog", "--out", work / "probe",
        "--issued", "0", "--expires", "1", *files,
    )  # fmt: skip
    entries = json.loads((work / "probe/index.json").read_bytes())["packages"]
    if (package, version, digest(subject)) not in {
        (entry["package"], entry["version"], entry["digest"]) for entry in entries
    }:
        raise Refused("compiler catalog holds different package bytes")
    return subject, payload, tests


def project_receipt(release, status, approve):
    """Bind a review to every release field. A given approval must match it."""
    review = digest(encoded({**release, "schema": PROJECT_REVIEW}))
    if approve is not None and approve != review:
        raise Refused(f"approval does not match the current review {review}")
    return {**release, "review": review, "status": status}


def publish_project(args):
    """Review a locked Project, or publish it when --approve repeats the review."""
    store = Store(args.store)
    package, version = check_name(args.package), check_version(args.version)
    name = f"{package}@{version}.json"
    if args.approve is not None and not DIGEST.fullmatch(args.approve):
        raise Refused("expected --approve sha256:DIGEST")
    namespace = store.authorize(package, args.token_file)
    project = Path(os.path.abspath(args.project))
    resolved = project.resolve(strict=True)
    if store.root.is_relative_to(resolved) or resolved.is_relative_to(store.root):
        raise Refused("keep the store and the project in separate directories")
    with tempfile.TemporaryDirectory(prefix="semaprax-publish-") as temporary:
        work = Path(temporary).resolve(strict=True)
        source = snapshot_tree(project, work / "project")
        with store.locked():
            existing = store.settled(name, source)
        solver = args.require_entry_proof
        if existing:
            if not solver:
                return project_receipt(existing, "already-published", args.approve)
            if "entry_proof" not in existing:
                raise Refused("published without required entry proof. Publish a new version")
        compiler_digest = compiler_hash(args.compiler)
        subject, payload, tests = checked_project(store, args.compiler, work, package, version)
        if solver:
            if payload["schema"] != PROJECT_SUBJECT:
                raise Refused("entry proof requires a direct locked library")
            if snapshot_tree(work / "project") != source:
                raise Refused("checked project changed")
            python_digest = compiler_hash(solver)
            raw = run_compiler(
                args.compiler, work, "verify", "--contracts", "project/semaprax.toml",
                "--solver", solver, "--scratch", work, "--exercise", "--strict-coverage", "--full",
            )
            proof = entry_receipt(
                raw, tests, work / "project", payload, compiler_digest, python_digest, Refused
            )
        if snapshot_tree(work / "project") != source:
            raise Refused("checked project changed")
    if compiler_hash(args.compiler) != compiler_digest:
        raise Refused("compiler changed during verification")
    release = {
        "schema": RELEASE,
        "package": package,
        "version": version,
        "namespace": namespace,
        "source": source,
        "subject": digest(subject),
        "compiler": compiler_digest,
    }
    if solver:
        release["entry_proof"] = proof
    receipt = project_receipt(release, "published", args.approve)
    with store.locked():
        store.confirm(namespace)
        # The project, its inputs or the coordinate can have changed meanwhile.
        existing = store.settled(name, source)
        if snapshot_tree(project) != source:
            raise Refused("project changed during verification")
        store.pinned(subject)
        if solver:
            if compiler_hash(args.compiler) != compiler_digest or compiler_hash(solver) != python_digest:
                raise Refused("compiler or solver changed during entry verification")
            if existing and "entry_proof" not in existing:
                raise Refused("published without required entry proof. Publish a new version")
            if existing and existing != release:
                raise Refused("existing release differs from fresh entry proof")
        if existing:
            return project_receipt(existing, "already-published", args.approve)
        if args.approve is None:
            return {
                **receipt,
                "status": "review",
                "capabilities": payload["capabilities"],
                "targets": payload["targets"],
                "minimum_compiler": payload["minimum_compiler"],
                "dependencies": payload["dependencies"],
                "inputs": payload["inputs"],
            }
        write_once(store.objects / (digest(subject)[7:] + ".json"), subject)
        write_once(store.releases / name, encoded(release))
    return receipt


def revoke(args):
    store = Store(args.store)
    package, version = check_name(args.package), check_version(args.version)
    name = f"{package}@{version}.json"
    namespace = store.authorize(package, args.token_file)
    if not 1 <= len(args.reason) <= 512 or not args.reason.isprintable():
        raise Refused("reason must be 1 to 512 printable characters")
    with store.locked():
        store.confirm(namespace)
        previous = store.revoked(name)
        if previous:
            return {**previous, "status": "already-revoked"}
        release = store.release(name)
        if release is None:
            raise Refused(f"{package}@{version} is not published")
        record = {
            "schema": REVOCATION,
            "package": package,
            "version": version,
            "subject": release["subject"],
            "reason": args.reason,
        }
        write_once(store.revocations / name, encoded(record))
    return {**record, "status": "revoked"}


def unblocked(store, names):
    """Split releases into exportable names and explained exclusions.

    Call this with the store locked. It only reads. Every release is checked,
    including revoked and blocked ones, so damage is never taken for a block.
    """
    for path in sorted(store.revocations.iterdir()):
        if not path.name.startswith("."):
            # This refuses a revocation whose release record is missing.
            store.revoked(path.name)
    selections, live, excluded = {}, [], []
    for name in names:
        coordinate = name.removesuffix(".json")
        release, revocation = store.release(name), store.revoked(name)
        revoked = []
        try:
            data = store.subject(release)
            store.pinned(data, revoked)
        except Refused as error:
            raise Refused(f"cannot check {coordinate}: {error}") from None
        subject = json.loads(data)
        project = subject["schema"] in PROJECT_SCHEMAS
        payload = subject["payload"]
        selections[coordinate] = {
            f"{row['package']}@{row['version']}" for row in payload["inputs"]
        } if project else set()
        row = {"coordinate": coordinate, "namespace": release["namespace"]}
        if revocation:
            excluded.append({**row, "status": "revoked", "reason": revocation["reason"]})
        elif revoked:
            direct = {dependency["package"] for dependency in payload["dependencies"]}
            excluded.append({**row, "status": "blocked", "revoked_inputs": [
                {
                    "coordinate": pin,
                    "dependency": "direct" if pin.split("@")[0] in direct else "transitive",
                }
                for pin in sorted(revoked)
            ]})
        else:
            live.append(name)
    # A subject lists its whole selection. Were an input built with anything
    # outside that list, a revocation below it could go unnoticed here.
    for coordinate, selection in selections.items():
        for pin in sorted(selection):
            if not selections[pin] <= selection:
                raise Refused(f"{coordinate} does not select every input of {pin}")
    return live, excluded


def snapshot(args):
    store = Store(args.store)
    out = Path(os.path.abspath(args.out))
    with (
        store.locked(),
        tempfile.TemporaryDirectory(prefix="semaprax-snapshot-") as temporary,
    ):
        work = Path(temporary).resolve(strict=True)
        names = sorted(
            p.name for p in store.releases.iterdir() if not p.name.startswith(".")
        )
        excluded = []
        if args.exclude_blocked:
            live, excluded = unblocked(store, names)
        else:
            live = [name for name in names if not store.revoked(name)]
        if not 1 <= len(live) <= MAX_RELEASES:
            kind = "unblocked, unrevoked" if args.exclude_blocked else "unrevoked"
            raise Refused(f"a catalog needs 1 to {MAX_RELEASES} {kind} releases")
        files = []
        for index, name in enumerate(live):
            release = store.release(name)
            if f"{release['package']}@{release['version']}.json" != name:
                raise Refused(f"release record does not match its name: {name}")
            subject = store.subject(release)
            try:
                # Strict in both modes: no exported release pins a revoked one.
                store.pinned(subject)
            except Refused as error:
                raise Refused(f"cannot include {name.removesuffix('.json')}: {error}") from None
            (work / f"{index}.json").write_bytes(subject)
            files.append(f"{index}.json")
        # The compiler replays every subject and renames the catalog into place.
        receipt = json.loads(
            run_compiler(
                args.compiler, work, "package", "catalog", "--out", out,
                "--issued", args.issued, "--expires", args.expires, *files,
            )  # fmt: skip
        )
    if not args.exclude_blocked:
        return {**receipt, "revoked": len(names) - len(live)}
    blocked = sum(row["status"] == "blocked" for row in excluded)
    return {
        **receipt,
        "revoked": len(excluded) - blocked,
        "blocked": blocked,
        "excluded": excluded,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)

    def command(name, action, *flags):
        child = commands.add_parser(name)
        child.set_defaults(action=action)
        for flag in ("store", *flags):
            kind = compiler_path if flag == "compiler" else str
            child.add_argument("--" + flag, required=True, type=kind)
        return child

    command("init", initialize).add_argument(
        "--grant", required=True, action="append", metavar="NAMESPACE=sha256:DIGEST"
    )
    command("grant", grant, "namespace", "digest").add_argument(
        "--replaces",
        metavar="sha256:DIGEST",
        help="replace this exact current digest instead of adding a namespace",
    )
    publication = command(
        "publish", publish, "compiler", "token-file", "package", "version", "source"
    )
    publication.add_argument(
        "--quality-target",
        choices=QUALITY_TARGETS,
        help="refuse unless static package quality passes for this target",
    )
    publication.add_argument(
        "--require-properties",
        action="store_true",
        help="refuse unless named tests and sampled postconditions pass",
    )
    publication.add_argument(
        "--require-proof", type=compiler_path, metavar="PYTHON",
        help="require generated checks and prove every scalar function with a trusted solver Python",
    )
    command(
        "publish-assets", publish, "compiler", "token-file", "package", "version", "project"
    ).set_defaults(quality_target=None, require_properties=False, require_proof=None)
    project = command(
        "publish-project", publish_project,
        "compiler", "token-file", "package", "version", "project",
    )
    project.add_argument(
        "--require-entry-proof", type=compiler_path, metavar="PYTHON",
        help="prove and exercise the linked scalar entry with a trusted solver Python",
    )
    project.add_argument(
        "--approve",
        metavar="sha256:DIGEST",
        help="publish only if this matches the review printed without it",
    )  # fmt: skip
    inspection = commands.add_parser(
        "quality", help="report package quality without a store or running its code"
    )
    inspection.set_defaults(action=quality)
    inspection.add_argument("--compiler", required=True, type=compiler_path)
    inspection.add_argument("--source", required=True)
    inspection.add_argument("--target", required=True, choices=QUALITY_TARGETS)
    inspection.add_argument("--json", action="store_true")
    command("revoke", revoke, "token-file", "package", "version", "reason")
    command("snapshot", snapshot, "compiler", "out", "issued", "expires").add_argument(
        "--exclude-blocked",
        action="store_true",
        help="leave out and report live releases that pin a revoked input",
    )
    args = parser.parse_args()
    try:
        receipt = args.action(args)
        if isinstance(receipt, str):
            output = (receipt.rstrip("\n") + "\n").encode(errors="backslashreplace")
        else:
            output = encoded(receipt)
    except (Refused, OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"refused: {error}", file=sys.stderr)
        return 1
    sys.stdout.buffer.write(output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
