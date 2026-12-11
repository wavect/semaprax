"""Hash packaged release assets using bounded memory."""

import hashlib


def asset_size_and_sha256(path):
    """Count and hash the same bytes from one read of a release asset."""
    digest = hashlib.sha256()
    size = 0
    with path.open("rb") as asset:
        buffer = bytearray(256 * 1024)
        view = memoryview(buffer)
        while count := asset.readinto(buffer):
            digest.update(view[:count])
            size += count
    return size, digest.hexdigest()
