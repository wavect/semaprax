"""Private no-follow storage for the two installed SEMAPRAX skill files."""

from contextlib import ExitStack
import os
from pathlib import Path
import stat

_NAMES = frozenset(("SKILL.md", "GUIDE.md"))
_CLIENTS = {"codex": ".agents", "claude": ".claude"}


def _inputs(project, client, files):
    if (
        not isinstance(project, Path)
        or not project.is_absolute()
        or project.resolve(strict=True) != project
        or not project.is_dir()
    ):
        raise ValueError("project must be a resolved absolute directory")
    if client not in _CLIENTS or type(files) is not dict or set(files) != _NAMES:
        raise ValueError("invalid skill installation")
    if any(type(value) is not bytes for value in files.values()):
        raise ValueError("skill files must be bytes")
    if not hasattr(os, "O_NOFOLLOW") or not hasattr(os, "O_DIRECTORY"):
        raise ValueError("no-follow directory operations unavailable")
    return (_CLIENTS[client], "skills", "semaprax")


def _open_dir(parent, name):
    return os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=parent)


def _walk(project, names, stack, made=None):
    current = os.open(project, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    stack.callback(os.close, current)
    for name in names:
        if made is not None:
            try:
                os.mkdir(name, 0o700, dir_fd=current)
                made.append((current, name))
            except FileExistsError:
                if name == names[-1]:
                    raise ValueError("skill destination already exists") from None
        current = _open_dir(current, name)
        stack.callback(os.close, current)
    return current


def _read_exact(directory, files):
    if set(os.listdir(directory)) != _NAMES:
        raise ValueError("installed skill has missing or extra files")
    identities = {}
    for name in sorted(_NAMES):
        fd = os.open(
            name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory
        )
        try:
            info = os.fstat(fd)
            if (
                not stat.S_ISREG(info.st_mode)
                or info.st_nlink != 1
                or info.st_size != len(files[name])
            ):
                raise ValueError("installed skill file differs")
            chunks = bytearray()
            while len(chunks) <= len(files[name]):
                part = os.read(fd, min(65536, len(files[name]) + 1 - len(chunks)))
                if not part:
                    break
                chunks.extend(part)
            if bytes(chunks) != files[name]:
                raise ValueError("installed skill file differs")
            identities[name] = (info.st_dev, info.st_ino)
        finally:
            os.close(fd)
    return identities


def inspect_files(project, client, files):
    names = _inputs(project, client, files)
    with ExitStack() as stack:
        directory = _walk(project, names, stack)
        _read_exact(directory, files)


def install(project, client, files):
    names = _inputs(project, client, files)
    with ExitStack() as stack:
        made = []
        written = []
        try:
            current = _walk(project, names, stack, made)
            for name in sorted(_NAMES):
                fd = os.open(
                    name,
                    os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW,
                    0o600,
                    dir_fd=current,
                )
                info = os.fstat(fd)
                written.append((current, name, info.st_dev, info.st_ino))
                with os.fdopen(fd, "wb") as stream:
                    stream.write(files[name])
            _read_exact(current, files)
        except BaseException:
            for parent, name, device, inode in reversed(written):
                try:
                    info = os.stat(name, dir_fd=parent, follow_symlinks=False)
                    if (info.st_dev, info.st_ino) == (device, inode):
                        os.unlink(name, dir_fd=parent)
                except OSError:
                    pass
            for parent, name in reversed(made):
                try:
                    os.rmdir(name, dir_fd=parent)
                except OSError:
                    pass
            raise


def uninstall(project, client, files):
    names = _inputs(project, client, files)
    with ExitStack() as stack:
        parent = _walk(project, names[:-1], stack)
        directory = _open_dir(parent, names[-1])
        stack.callback(os.close, directory)
        identities = _read_exact(directory, files)
        for name in sorted(_NAMES):
            info = os.stat(name, dir_fd=directory, follow_symlinks=False)
            if (info.st_dev, info.st_ino) != identities[name] or not stat.S_ISREG(
                info.st_mode
            ):
                raise ValueError("installed skill changed")
        for name in sorted(_NAMES):
            os.unlink(name, dir_fd=directory)
        os.rmdir(names[-1], dir_fd=parent)
