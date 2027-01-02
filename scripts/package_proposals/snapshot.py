"""Bounded snapshots of operator-staged directories. Never follow a child link."""

import hashlib
import json
import os
from pathlib import Path
import stat

DIRECTORY = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
MAX_FILE = 17 * 1024 * 1024
MAX_TREE = 72 * 1024 * 1024


def digest(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def encode(value):
    return (
        json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n"
    ).encode()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read(path, limit, parent=None):
    fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW, dir_fd=parent)
    with os.fdopen(fd, "rb") as stream:
        info = os.fstat(fd)
        require(
            stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
            "expected private regular file",
        )
        data = stream.read(limit + 1)
        require(len(data) == info.st_size <= limit, "file changed or exceeds bound")
        return data


def snapshot(root: Path, destination=None):
    """Hash all relative names and file bytes, optionally copying the same bytes."""
    remaining, entries = MAX_TREE, {}

    def visit(directory, prefix):
        nonlocal remaining
        require(len(prefix.parts) <= 12, "directory nesting limit")
        with os.scandir(directory) as children:
            for entry in children:
                name = entry.name
                path = prefix / name
                key = path.as_posix()
                require(
                    len(entries) < 256 and len(key.encode()) <= 1024,
                    "tree exceeds bound",
                )
                if entry.is_dir(follow_symlinks=False):
                    entries[key] = None
                    if destination:
                        (destination / path).mkdir(mode=0o700)
                    child = os.open(name, DIRECTORY, dir_fd=directory)
                    try:
                        visit(child, path)
                    finally:
                        os.close(child)
                else:
                    raw = read(name, min(MAX_FILE, remaining), directory)
                    remaining -= len(raw)
                    entries[key] = digest(raw)
                    if destination:
                        with (destination / path).open("xb") as file:
                            file.write(raw)

    if destination:
        destination.mkdir(mode=0o700)
    directory = os.open(root, DIRECTORY)
    try:
        visit(directory, Path())
    finally:
        os.close(directory)
    return digest(encode(entries))
