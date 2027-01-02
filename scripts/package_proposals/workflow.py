"""Prepare review directories under an operator-held, local-only grant."""

import argparse
import contextlib
import fcntl
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import candidate  # noqa: E402
from population import discover  # noqa: E402
from snapshot import DIRECTORY, MAX_FILE, digest, encode, read, require, snapshot  # noqa: E402

INDEX = "semaprax.consumer-consent.v1"
SCHEMA = "semaprax.package-proposals.v1"
ERRORS = (
    OSError,
    ValueError,
    KeyError,
    TypeError,
    RecursionError,
    subprocess.SubprocessError,
)


def private(root):
    require(
        root.is_absolute() and root.resolve(strict=True) == root,
        "expected canonical directory",
    )
    info = root.stat()
    require(
        stat.S_ISDIR(info.st_mode)
        and info.st_uid == os.geteuid()
        and not info.st_mode & 0o077,
        "expected operator-only directory",
    )


def consent(root, pin, trigger, at):
    raw = read(root / "consent.json", 65536)
    require(digest(raw) == pin, "consent changed")
    index = json.loads(raw)
    require(
        raw == encode(index)
        and type(index) is dict
        and set(index) == {"schema", "release", "consumers", "issued", "expires"}
        and index["schema"] == INDEX,
        "invalid consent index",
    )
    start, end = index["issued"], index["expires"]
    require(
        type(start) is type(end) is type(at) is int
        and 0 <= start <= at < end
        and end - start <= 604800,
        "expired consent",
    )
    release = index["release"]
    require(
        type(release) is dict
        and set(release) == {"package", "version", "pin"}
        and all(type(v) is str for v in release.values())
        and re.fullmatch(r"[a-z][a-z0-9._-]{0,127}", release["package"])
        and candidate.VERSION.fullmatch(release["version"])
        and candidate.PIN.fullmatch(release["pin"])
        and trigger == release["package"] + "@" + release["version"],
        "release mismatch",
    )
    rows = index["consumers"]
    require(type(rows) is list and 1 <= len(rows) <= 8, "consumer count")
    prior = ""
    for row in rows:
        require(
            type(row) is dict
            and set(row) == {"name", "revision", "local_draft"}
            and type(row["local_draft"]) is bool
            and re.fullmatch(r"[a-z][a-z0-9_-]{0,47}", row["name"])
            and prior < row["name"]
            and candidate.PIN.fullmatch(row["revision"]),
            "invalid or unordered consumer",
        )
        prior = row["name"]
    return index


def release_bytes(catalog, release, at):
    require(not catalog.is_symlink(), "linked catalog")
    raw = read(catalog / "index.json", 1048576)
    require(digest(raw) == release["pin"], "catalog changed")
    directory = json.loads(raw)
    require(
        directory["schema"] == "semaprax.source-catalog.v1"
        and directory["issued"] <= at < directory["expires"],
        "expired catalog",
    )
    (entry,) = [
        e
        for e in directory["packages"]
        if e["package"] == release["package"] and e["version"] == release["version"]
    ]
    require(candidate.PIN.fullmatch(entry["digest"]), "invalid object digest")
    subject = read(catalog / (entry["digest"][7:] + ".json"), MAX_FILE)
    require(
        digest(subject) == entry["digest"] and len(subject) == entry["bytes"],
        "release object changed",
    )
    return entry["digest"]


class Runner:
    """Only invoke fixed operations on a trusted local compiler with no host grants."""

    def __init__(self, compiler, work):
        self.compiler = compiler
        self.work = work
        self.remaining = 12

    def __call__(self, *args):
        require(self.remaining > 0, "work limit")
        self.remaining -= 1
        result = subprocess.run(
            [self.compiler, *args],
            cwd=self.work,
            stdin=subprocess.DEVNULL,
            env={"TMPDIR": str(self.work)},
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=30,
            check=False,
        )
        require(
            result.returncode == 0 and len(result.stdout) <= 4194304, "compiler refused"
        )
        return result.stdout


def prepare_one(settings, index, row, released, result, work):
    root, outbox = settings.root, settings.outbox
    source = root / "consumers" / row["name"]
    release = index["release"]
    identity = {
        "name": row["name"],
        "revision": row["revision"],
        "package": release["package"],
        "version": release["version"],
        "subject": released,
    }
    key = digest(encode(identity))[7:]
    destination = outbox / key

    def recheck():
        require(
            consent(root, settings.pin, settings.release, settings.at) == index,
            "consent changed",
        )
        require(
            release_bytes(root / "catalog", release, settings.at) == released,
            "release changed",
        )
        require(
            not (root / "consumers").is_symlink()
            and snapshot(source) == row["revision"],
            "consumer changed",
        )

    result["stage"] = "inputs"
    require(not (root / "consumers").is_symlink(), "linked population")
    if os.path.lexists(destination):
        # A previous delivery is never input to a new review or an approval.
        result["stage"] = "prior_draft"
        require(not destination.is_symlink(), "linked draft")
        record = json.loads(read(destination / "proposal.json", 4194304))
        require(
            record["identity"] == identity
            and record["tree"] == snapshot(destination / "project"),
            "prior draft changed",
        )
        recheck()
        result.update(status="already_prepared", draft=key)
        return
    original = work / "original"
    require(snapshot(source, original) == row["revision"], "stale consumer")
    run = Runner(settings.compiler, work)
    result["stage"] = "lock"
    run("lock", original, "--verify")
    result["stage"] = "discovery"
    paths = discover(original, release["package"])
    if not paths:
        recheck()
        result.update(status="unrelated")
        return
    result.update(stage="candidate", paths=paths)
    catalog = work / "catalog"
    snapshot(root / "catalog", catalog)
    release_bytes(catalog, release, settings.at)
    draft = work / "draft"
    draft.mkdir(mode=0o700)
    project = draft / "project"
    try:
        proposal = candidate.prepare(
            run, original, project, release, catalog, settings.at, paths
        )
    except ValueError as error:
        # Only the fixed stage is public. Compiler output may contain source.
        if str(error).startswith("candidate tests"):
            result["stage"] = "tests"
        raise
    record = dict(
        identity=identity, index=settings.pin, proposal=proposal, tree=snapshot(project)
    )
    (draft / "proposal.json").write_bytes(encode(record))
    result["stage"] = "dispatch"
    recheck()
    require(not os.path.lexists(destination), "draft exists")
    draft.rename(destination)
    result.update(status="prepared", draft=key, tests=proposal["tests"])


def execute(settings):
    require(settings.allow_local_drafts, "local draft permission required")
    root, outbox = settings.root, settings.outbox
    private(root)
    private(outbox)
    require(
        not root.is_relative_to(outbox) and not outbox.is_relative_to(root),
        "keep the outbox separate",
    )
    require(
        settings.compiler.is_absolute() and settings.compiler.is_file(), "compiler path"
    )
    results = []
    with contextlib.ExitStack() as stack:
        fd = os.open(outbox, DIRECTORY)
        stack.callback(os.close, fd)
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        index = consent(root, settings.pin, settings.release, settings.at)
        released = release_bytes(root / "catalog", index["release"], settings.at)
        for row in index["consumers"]:
            result = dict(name=row["name"], revision=row["revision"])
            results.append(result)
            if not row["local_draft"]:
                result["status"] = "declined"
                continue
            try:
                with tempfile.TemporaryDirectory(
                    dir=outbox, prefix=".prepare-"
                ) as work:
                    prepare_one(settings, index, row, released, result, Path(work))
                result.pop("stage", None)
            except ERRORS:
                result.setdefault("stage", "scratch")
                result.setdefault("status", "refused")
    return dict(
        schema=SCHEMA,
        index=settings.pin,
        release=settings.release,
        subject=released,
        at=settings.at,
        status="partial"
        if any(r["status"] == "refused" for r in results)
        else "complete",
        consumers=results,
        outbound=0,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_subparsers(dest="action", required=True)
    revision = action.add_parser("revision")
    revision.add_argument("project", type=Path)
    prepare = action.add_parser("prepare")
    for option in ("compiler", "root", "outbox"):
        prepare.add_argument("--" + option, type=Path, required=True)
    prepare.add_argument("--pin", required=True)
    prepare.add_argument("--release", required=True)
    prepare.add_argument("--at", type=int, required=True)
    prepare.add_argument("--allow-local-drafts", action="store_true", required=True)
    settings = parser.parse_args()
    try:
        if settings.action == "revision":
            print(snapshot(settings.project))
            return 0
        report = execute(settings)
        sys.stdout.buffer.write(encode(report))
        return int(report["status"] != "complete")
    except ERRORS:
        print("refused proposal inputs, authority or workspace", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
