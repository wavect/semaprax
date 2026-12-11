"""File I/O shared by pilot capture and offline replay."""

import hashlib
import os


def file_sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def write_all(fd, body, no_progress):
    remaining = memoryview(body)
    while remaining:
        count = os.write(fd, remaining)
        if count <= 0:
            raise ValueError(no_progress)
        remaining = remaining[count:]


def write_exclusive(path, body, *, unavailable, no_progress):
    """Create one output, cleaning up a partial write while its name still matches."""
    if not hasattr(os, "O_NOFOLLOW"):
        raise ValueError(unavailable)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    try:
        write_all(fd, body, no_progress)
    except (OSError, ValueError):
        try:
            if os.path.samestat(os.fstat(fd), os.stat(path, follow_symlinks=False)):
                os.unlink(path)
        except OSError:
            pass
        raise
    finally:
        os.close(fd)
