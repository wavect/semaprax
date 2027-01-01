"""Read a provider's canonical source through a compiler-authenticated project."""

from contextlib import ExitStack
import os
import stat
import subprocess
import tempfile
import tomllib

import review
from regression import require

MAX_SUBJECT = 17 << 20
MAX_LOCK = 1 << 20
SUBJECTS = {
    "semaprax.offline-semantic-package-subject.v3",
    "semaprax.offline-semantic-package-subject.v4",
}


def _read(root, name, limit):
    """Descend from the manifest directory without following provider symlinks."""
    parts = name.split("/")
    require(all(p not in ("", ".", "..") for p in parts), "invalid project path")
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
        require(
            stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= limit,
            "invalid project file",
        )
        with os.fdopen(fd, "rb", closefd=False) as stream:
            data = stream.read(limit + 1)
        require(len(data) == info.st_size, "project file changed")
        return data


def _projection(compiler, manifest, joined):
    args = ["lock", manifest] if joined else ["verify", "--contract-source", manifest]
    with tempfile.TemporaryFile() as output:
        result = subprocess.run(
            [compiler, *args],
            cwd=manifest.parent,
            env={"LC_ALL": "C"},
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=subprocess.DEVNULL,
            timeout=60,
        )
        require(
            result.returncode == 0,
            "locked projection refused, check semaprax lock --verify and the project profile",
        )
        output.seek(0)
        data = output.read(review.MAX_GRAPH + 1)
    return data, review.decode(data)


def _path(manifest, package):
    # This lookup only locates candidate bytes. Both manifest and provider
    # must match the independent digests in the compiler's held-file report.
    entry = tomllib.loads(manifest.decode("utf-8"))["dependency-sources"]
    for part in package.split("."):
        entry = entry[part]
    require(type(entry) is str and entry.endswith(".json"), "invalid subject path")
    return entry


def snapshot(compiler, manifest, package):
    require(
        manifest.is_absolute() and manifest.name == "semaprax.toml",
        "expected an absolute semaprax.toml path",
    )
    root = manifest.parent
    lock = _read(root, "semaprax.lock", MAX_LOCK)
    envelope = review.decode(lock)
    schema = envelope["schema"]
    require(
        schema in ("semaprax.project-lock.v1", "semaprax.program-lock.v1"),
        "unsupported project lock",
    )
    joined = schema == "semaprax.program-lock.v1"
    raw, projection = _projection(compiler, manifest, joined)
    if joined:
        # The default lock command returns freshly checked canonical bytes.
        require(raw == lock, "stale joined program lock")
        project = projection["payload"]
        expected = project["manifest_digest"]
    else:
        # This command verifies the scalar lock and inventories even providers
        # whose generic functions do not appear in the entry projection.
        project = projection["project"]
        require(
            projection["schema"] == "semaprax.contract-source.v1"
            and projection["authority"] == "none"
            and project["scope"] == "scalar_entry"
            and project["lock"] == envelope["digest"],
            "invalid scalar projection",
        )
        expected = project["manifest"]
    candidates = [s for s in project["subjects"] if s["name"] == package]
    require(len(candidates) == 1, "expected exactly one locked provider")
    subject = candidates[0]
    text = _read(root, manifest.name, 64 << 10)
    require(review.digest(text) == expected, "manifest drift")
    path = subject["path"] if joined else _path(text, package)
    payload = _read(root, path, MAX_SUBJECT)
    require(review.digest(payload) == subject["file_digest"], "provider file drift")
    doc = review.decode(payload, MAX_SUBJECT)
    body = doc["payload"]
    require(
        doc["schema"] in SUBJECTS
        and body["schema"] == doc["schema"]
        and doc["digest"] == subject["subject_digest"]
        and body["package"] == package
        and body["version"] == subject["version"],
        "provider binding mismatch",
    )
    source = body["report"]["payload"]["source"]
    data = source["text"].encode("utf-8")
    require(
        source["schema"] == "semaprax.canonical-source.v1"
        and len(data) == source["bytes"]
        and len(data) <= review.MAX_SOURCE,
        "invalid provider source",
    )
    return data, dict(
        schema=schema,
        lock=envelope["digest"],
        lock_file=review.digest(lock),
        projection=review.digest(raw),
        manifest=expected,
        package=package,
        version=subject["version"],
        path=path,
        subject_schema=doc["schema"],
        subject=doc["digest"],
        file=subject["file_digest"],
        revision=source["revision"],
    )
