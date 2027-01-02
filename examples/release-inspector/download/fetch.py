"""Host for the release inspector's explicit download request on POSIX."""
import contextlib
import json
import math
import os
from pathlib import Path
import re
import secrets
import subprocess
import time

from transport import Failure, Grant, download


def acquire(verifier: str, grant: Grant | None, directory: Path | None,
            name: str, limit: int, *, expected=None, timeout=15.0,
            cancelled=lambda: False, replay=None) -> dict:
    """The host supplies a private staging directory and an exact transport grant.

    Replay takes a local binary reader in place of transport authority. Treat
    the executable and the directory owner as trusted throughout the call.
    """
    if (directory is None or not directory.is_absolute() or not os.path.isabs(verifier)
            or not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}", name)
            or (grant is None) != (replay is not None)
            or type(limit) is not int or not 1 <= limit <= 1 << 30
            or not math.isfinite(timeout) or timeout <= 0
            or (expected is not None and not re.fullmatch(r"[0-9a-f]{64}", expected))):
        raise Failure("policy")
    deadline = time.monotonic() + timeout

    def remaining():
        if cancelled():
            raise Failure("cancelled")
        left = deadline - time.monotonic()
        if left <= 0:
            raise Failure("timeout")
        return left

    def checked(args, source):
        try:
            result = subprocess.run(
                [verifier, *args], stdin=source, stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL, env={}, timeout=remaining(), check=True,
            )
            response = json.loads(result.stdout)
            if not isinstance(response, dict):
                raise Failure("verifier")
            return response
        except subprocess.TimeoutExpired:
            raise Failure("timeout") from None
        except (ValueError, OSError, subprocess.CalledProcessError):
            raise Failure("verifier") from None

    request = checked(["download", str(limit), expected or "-"], subprocess.DEVNULL)
    if request != {"schema": "semaprax.download.v1", "source": "release",
                   "destination": "new-archive", "limit": limit, "pinned": expected is not None}:
        raise Failure("verifier")
    stage = ".download-" + secrets.token_hex(16)
    try:
        root = os.open(directory, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    except OSError:
        raise Failure("policy") from None
    fd = None
    count = peak = 0

    def consume(block):
        nonlocal count, peak
        remaining()
        if not 0 < len(block) <= 16384 or len(block) > limit - count:
            raise Failure("capacity")
        peak = max(peak, len(block))
        pending = memoryview(block)
        while pending:
            remaining()
            size = os.write(fd, pending)
            if size <= 0:
                raise Failure("write")
            pending = pending[size:]
            count += size

    try:
        try:
            os.stat(name, dir_fd=root, follow_symlinks=False)
        except FileNotFoundError:
            pass
        else:
            raise Failure("exists")
        fd = os.open(stage, os.O_RDWR | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=root)
        if replay is None:
            download(grant, limit, deadline, cancelled, consume)
        else:
            while True:
                remaining()
                block = replay.read(16384)
                if block == b"":
                    break
                consume(block)
        remaining()
        os.fsync(fd)
        os.lseek(fd, 0, os.SEEK_SET)
        report = checked([], fd)
        actual = report.get("sha256")
        if (report.get("schema") != "semaprax.stream-verification.v1"
                or report.get("status") != "measured" or report.get("bytes") != count
                or not isinstance(actual, str) or not re.fullmatch(r"[0-9a-f]{64}", actual)):
            raise Failure("verifier")
        if expected is not None and actual != expected:
            raise Failure("digest")
        remaining()
        # A same-directory hard link is an atomic no-replace publication.
        os.link(stage, name, src_dir_fd=root, dst_dir_fd=root, follow_symlinks=False)
        return {"bytes": count, "sha256": actual, "peak_block": peak}
    except FileExistsError:
        raise Failure("exists") from None
    except OSError:
        raise Failure("write") from None
    finally:
        if fd is not None:
            with contextlib.suppress(OSError):
                os.close(fd)
            with contextlib.suppress(OSError):
                os.unlink(stage, dir_fd=root)
        with contextlib.suppress(OSError):
            os.close(root)
