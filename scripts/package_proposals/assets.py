"""Read a producer's declared package assets without following links.

Refusals never include project paths, file names or file contents.
"""

from __future__ import annotations

import hashlib
import json
import os
import pathlib
import re
import stat
import unicodedata

SCHEMA = "semaprax.package-assets.v1"
MANIFEST = "assets.json"
ROOT = "assets"
MAX_ASSETS = 16
MAX_ASSET_BYTES = 4096
MAX_TOTAL_BYTES = 8192
MAX_FILE_NAME_BYTES = 128
MAX_MANIFEST_BYTES = 32 * 1024

_NAME = re.compile(r"[a-z][a-z0-9_]{0,31}")
_DIGEST = re.compile(r"sha256:[0-9a-f]{64}")


def _require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _unique(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result = dict(pairs)
    _require(len(result) == len(pairs), "duplicate manifest key")
    return result


def _valid_file(name: object) -> bool:
    return (
        isinstance(name, str)
        and name != ""
        and not any(
            c in "/\\:" or unicodedata.category(c) in ("Cc", "Cs") for c in name
        )
        and not name.startswith(".")
        and not name.endswith((" ", "."))
        and unicodedata.is_normalized("NFC", name)
        and len(name.encode("utf-8")) <= MAX_FILE_NAME_BYTES
    )


def _parse(raw: bytes) -> list[dict]:
    try:
        manifest = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique)
    except (ValueError, RecursionError):
        raise ValueError("asset manifest is not valid unique-key JSON") from None
    _require(
        isinstance(manifest, dict)
        and manifest.keys() == {"schema", "assets"}
        and manifest["schema"] == SCHEMA
        and isinstance(manifest["assets"], list),
        "asset manifest does not match its schema",
    )
    entries = manifest["assets"]
    _require(1 <= len(entries) <= MAX_ASSETS, "asset count is out of range")
    previous = ""
    files: set[str] = set()
    total = 0
    for entry in entries:
        _require(
            isinstance(entry, dict)
            and entry.keys() == {"name", "file", "bytes", "sha256"},
            "asset entry does not match its schema",
        )
        name, file, size, digest = (
            entry[key] for key in ("name", "file", "bytes", "sha256")
        )
        _require(
            isinstance(name, str) and _NAME.fullmatch(name) is not None,
            "asset name is invalid",
        )
        _require(name > previous, "asset names are not strictly sorted")
        previous = name
        _require(_valid_file(file), "asset file name is invalid")
        folded = unicodedata.normalize("NFC", file.casefold())
        _require(folded not in files, "asset file names are ambiguous")
        files.add(folded)
        # type() rather than isinstance(): JSON true must not pass as 1.
        _require(
            type(size) is int and 0 <= size <= MAX_ASSET_BYTES,
            "asset byte count is out of range",
        )
        total += size
        _require(total <= MAX_TOTAL_BYTES, "assets exceed the total byte limit")
        _require(
            isinstance(digest, str) and _DIGEST.fullmatch(digest) is not None,
            "asset digest is invalid",
        )
    return entries


def _signature(info: os.stat_result) -> tuple[int, ...]:
    return (
        info.st_dev,
        info.st_ino,
        info.st_mode,
        info.st_nlink,
        info.st_size,
        info.st_mtime_ns,
        info.st_ctime_ns,
    )


def _stat(name: str, directory: int) -> tuple[int, ...]:
    return _signature(os.stat(name, dir_fd=directory, follow_symlinks=False))


def _open_directory(path: str | pathlib.Path, parent: int | None = None) -> int:
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_NONBLOCK
    return os.open(path, flags, dir_fd=parent)


def _read_file(name: str, directory: int, limit: int) -> tuple[bytes, tuple[int, ...]]:
    # Check before opening so devices are never opened, and again on the
    # descriptor. O_NONBLOCK covers a FIFO swapped in between the two.
    before = os.stat(name, dir_fd=directory, follow_symlinks=False)
    _require(
        stat.S_ISREG(before.st_mode) and before.st_nlink == 1,
        "package input is not a regular file with one link",
    )
    _require(before.st_size <= limit, "package input exceeds its byte limit")
    signature = _signature(before)
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
    with os.fdopen(fd, "rb") as stream:
        _require(
            _signature(os.fstat(fd)) == signature, "package input changed during read"
        )
        data = stream.read(limit + 1)
        _require(
            _signature(os.fstat(fd)) == signature and len(data) == before.st_size,
            "package input changed during read",
        )
    return data, signature


def _check_inventory(directory: int, expected: set[str]) -> None:
    found: set[str] = set()
    with os.scandir(directory) as listing:
        for item in listing:
            found.add(item.name)
            if len(found) > len(expected):
                break
    _require(found == expected, "asset directory does not match the manifest")


def _read(project: pathlib.Path) -> dict[str, bytes]:
    project_fd = _open_directory(project)
    try:
        raw, manifest_signature = _read_file(MANIFEST, project_fd, MAX_MANIFEST_BYTES)
        entries = _parse(raw)
        expected = {entry["file"] for entry in entries}
        root_fd = _open_directory(ROOT, project_fd)
        try:
            root_signature = _signature(os.fstat(root_fd))
            _check_inventory(root_fd, expected)
            assets: dict[str, bytes] = {}
            signatures: dict[str, tuple[int, ...]] = {}
            for entry in entries:
                data, signature = _read_file(entry["file"], root_fd, entry["bytes"])
                _require(len(data) == entry["bytes"], "asset byte count does not match")
                _require(
                    "sha256:" + hashlib.sha256(data).hexdigest() == entry["sha256"],
                    "asset digest does not match",
                )
                assets[entry["name"]] = data
                signatures[entry["file"]] = signature
            # Recheck every name so the result describes one unchanged tree.
            _check_inventory(root_fd, expected)
            _require(
                all(_stat(file, root_fd) == old for file, old in signatures.items())
                and _signature(os.fstat(root_fd)) == root_signature
                and _stat(ROOT, project_fd) == root_signature
                and _stat(MANIFEST, project_fd) == manifest_signature,
                "package inputs changed during read",
            )
            return assets
        finally:
            os.close(root_fd)
    finally:
        os.close(project_fd)


def read_assets(project: pathlib.Path) -> dict[str, bytes]:
    """Return verified bytes by logical name, in manifest order.

    Raises ValueError for a refused declaration or tree, OSError for failed I/O.
    """
    _require(
        hasattr(os, "O_NOFOLLOW") and os.open in os.supports_dir_fd,
        "package assets require no-follow directory access",
    )
    try:
        return _read(project)
    except OSError as error:
        # The original message and filename attribute can expose local paths.
        raise OSError(error.errno, "package assets could not be read") from None
