"""Bounded local artifact input for the offline ELF and Mach-O metadata readers."""

import os
import stat

MAX_BYTES = 64 * 1024 * 1024


class Refusal(ValueError):
    pass


def require(condition, reason):
    if not condition:
        raise Refusal(reason)


def read_regular(path):
    flags = os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_BINARY", 0)
    require(stat.S_ISREG(path.lstat().st_mode), "regular_file_required")
    with os.fdopen(os.open(path, flags | getattr(os, "O_NOFOLLOW", 0)), "rb") as f:
        info = os.fstat(f.fileno())
        require(stat.S_ISREG(info.st_mode), "regular_file_required")
        require(info.st_size <= MAX_BYTES, "artifact_limit")
        data = f.read(info.st_size + 1)
        require(len(data) == info.st_size, "artifact_changed")
        return data
