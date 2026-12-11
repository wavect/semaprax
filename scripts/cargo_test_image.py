"""Identify a Cargo test executable inside a checkout-private target directory."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path


def build_messages(log: Path):
    """Yield Cargo JSON objects, skipping ordinary compiler output."""
    with log.open('rb') as stream:
        for line in stream:
            if not line.lstrip().startswith(b'{'):
                continue
            try:
                message = json.loads(line.decode('utf-8'))
            except json.JSONDecodeError:
                continue
            if isinstance(message, dict):
                yield message


def successful_build(events: list) -> bool:
    # Python otherwise treats the JSON numbers 1 and 1.0 as true.
    return len(events) == 1 and events[0] is True


def test_executable(message: dict) -> Path | None:
    path = message.get('executable')
    profile = message.get('profile')
    if (message.get('reason') == 'compiler-artifact' and isinstance(profile, dict)
            and profile.get('test') is True and isinstance(path, str) and path):
        return Path(path)
    return None


def matches_target(message: dict, root: Path, name: str, kind: str, source: str) -> bool:
    target = message.get('target')
    return (message.get('manifest_path') == str(root / 'Cargo.toml') and isinstance(target, dict)
            and target.get('name') == name and target.get('kind') == [kind]
            and target.get('src_path') == str(root / source))


def _stream_digest(stream) -> str:
    digest = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b''):
        digest.update(chunk)
    return digest.hexdigest()


def file_digest(path: Path) -> str:
    with path.open('rb') as stream:
        return _stream_digest(stream)


def binary_snapshot(binary: Path, root: Path, target: Path, host: str = '') -> dict:
    target_dir = target.resolve()
    deps = (target / host / 'debug/deps').resolve()
    if (not target_dir.is_relative_to(root.resolve()) or not deps.is_relative_to(target_dir)
            or binary.is_symlink() or not binary.is_file() or not os.access(binary, os.X_OK)
            or not binary.resolve().is_relative_to(deps)):
        raise RuntimeError('unexpected test executable identity')

    def identity(stat):
        return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns

    with binary.open('rb') as stream:
        before = os.fstat(stream.fileno())
        digest = _stream_digest(stream)
        after = binary.stat()
        if before.st_size <= 0 or identity(before) != identity(after):
            raise RuntimeError('test executable changed during authentication')
    return {'path': str(binary.relative_to(root)), 'bytes': after.st_size,
            'sha256': digest, 'device': after.st_dev, 'inode': after.st_ino,
            'mtime_ns': after.st_mtime_ns}
