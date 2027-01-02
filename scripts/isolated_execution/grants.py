"""Operator consent, finite allowance and the single execution slot.

The operator owns the state directory and grants.json. Each admission leaves
one empty file named after the grant, a digest of its whole policy record and
the use number. Removing those files resets the allowance.
"""

from contextlib import contextmanager
import fcntl
import hashlib
import hmac
import json
import os
import re
import stat
import time

POLICY = "grants.json"
SLOT = "slot.lock"
MARKER = "active.lock"
MAX_POLICY = 131072
FIELDS = {
    "id",
    "principal",
    "token_sha256",
    "source_sha256",
    "compiler_sha256",
    "operation",
    "expires",
    "uses",
}
HEX = r"[0-9a-f]{64}"
PATTERNS = {
    "id": r"[0-9a-f]{32}",
    "principal": r"[a-z][a-z0-9_-]{0,31}",
    "token_sha256": HEX,
    "source_sha256": HEX,
    "compiler_sha256": HEX,
    "operation": r"check|interpret",
}
OPEN = os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC


class Denied(Exception):
    """Carries exactly DENIED, BUSY, EXHAUSTED or QUARANTINED."""


def _require(condition):
    if not condition:
        raise ValueError


def _matches(pattern, value):
    return isinstance(value, str) and re.fullmatch(pattern, value) is not None


def _unique(items):
    result = dict(items)
    _require(len(result) == len(items))
    return result


def _regular(descriptor):
    info = os.fstat(descriptor)
    _require(
        stat.S_ISREG(info.st_mode)
        and info.st_uid == os.getuid()
        and stat.S_IMODE(info.st_mode) == 0o600
        and info.st_nlink == 1
    )


def _open_state(state):
    _require(state.is_absolute() and state.resolve(strict=True) == state)
    root = os.open(state, os.O_RDONLY | os.O_DIRECTORY | OPEN)
    try:
        info = os.fstat(root)
        _require(info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o700)
    except BaseException:
        os.close(root)
        raise
    return root


def _policy(root):
    with os.fdopen(os.open(POLICY, os.O_RDONLY | OPEN, dir_fd=root), "rb") as file:
        _regular(file.fileno())
        raw = file.read(MAX_POLICY + 1)
    _require(len(raw) <= MAX_POLICY)
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique)
    _require(isinstance(data, dict) and set(data) == {"grants"})
    grants = data["grants"]
    _require(isinstance(grants, list) and 1 <= len(grants) <= 64)
    ids, routes, owners = set(), set(), {}
    for grant in grants:
        _require(isinstance(grant, dict) and set(grant) == FIELDS)
        _require(all(_matches(p, grant[name]) for name, p in PATTERNS.items()))
        # bool is an int subclass, so compare the exact type.
        _require(type(grant["expires"]) is int and grant["expires"] > 0)
        _require(type(grant["uses"]) is int and 1 <= grant["uses"] <= 32)
        token = grant["token_sha256"]
        route = (token, grant["operation"], grant["source_sha256"])
        _require(grant["id"] not in ids and route not in routes)
        _require(owners.setdefault(token, grant["principal"]) == grant["principal"])
        ids.add(grant["id"])
        routes.add(route)
    return grants


def _select(root, token_sha256, operation, source_sha256, compiler_sha256):
    wanted = (token_sha256, operation, source_sha256, compiler_sha256)
    fields = ("token_sha256", "operation", "source_sha256", "compiler_sha256")
    found = None
    for grant in _policy(root):
        same = [hmac.compare_digest(grant[f], w) for f, w in zip(fields, wanted)]
        if all(same):
            found = grant
    _require(found is not None and time.time() < found["expires"])
    return found


def _lock(root):
    slot = os.open(SLOT, os.O_RDWR | os.O_CREAT | OPEN, 0o600, dir_fd=root)
    try:
        _regular(slot)
        try:
            fcntl.flock(slot, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise Denied("BUSY") from None
    except BaseException:
        os.close(slot)
        raise
    return slot


def _settled(root):
    """Refuse while an earlier invocation is unreclaimed. The caller holds the slot."""
    try:
        os.stat(MARKER, dir_fd=root, follow_symlinks=False)
    except FileNotFoundError:
        return
    raise Denied("QUARANTINED")


def _sync(root, descriptor):
    """Make a new directory entry durable."""
    os.fsync(descriptor)
    os.fsync(root)
    # On macOS fsync alone can leave the entry in the drive cache.
    if hasattr(fcntl, "F_FULLFSYNC"):
        fcntl.fcntl(descriptor, fcntl.F_FULLFSYNC)


def _charge(root, grant):
    """Record one use durably. The caller holds the slot."""
    record = json.dumps(grant, sort_keys=True, separators=(",", ":"))
    digest = hashlib.sha256(record.encode()).hexdigest()
    prefix = f"spent-{grant['id']}-"
    spent = {name for name in os.listdir(root) if name.startswith(prefix)}
    # A gap, an unknown name or a record edited after its first use fails here.
    _require(spent == {f"{prefix}{digest}-{n:02}" for n in range(len(spent))})
    if len(spent) >= grant["uses"]:
        raise Denied("EXHAUSTED")
    use = os.open(
        f"{prefix}{digest}-{len(spent):02}",
        os.O_WRONLY | os.O_CREAT | os.O_EXCL | OPEN,
        0o600,
        dir_fd=root,
    )
    try:
        _sync(root, use)
    finally:
        os.close(use)


def _claim(state, token, operation, source_sha256, compiler_sha256):
    _require(_matches(HEX, token) and _matches(PATTERNS["operation"], operation))
    _require(_matches(HEX, source_sha256) and _matches(HEX, compiler_sha256))
    wanted = (
        hashlib.sha256(token.encode()).hexdigest(),
        operation,
        source_sha256,
        compiler_sha256,
    )
    root = _open_state(state)
    try:
        # Check consent first so that an unapproved caller never takes the slot
        # or learns that it is busy. Read again under the slot before charging.
        _select(root, *wanted)
        slot = _lock(root)
        try:
            grant = _select(root, *wanted)
            _settled(root)
            _charge(root, grant)
        except BaseException:
            os.close(slot)
            raise
        return slot, grant["principal"]
    finally:
        os.close(root)


@contextmanager
def admit(state, token, operation, source_sha256, compiler_sha256):
    """Charge one use, then hold the slot until the context exits."""
    try:
        slot, principal = _claim(
            state, token, operation, source_sha256, compiler_sha256
        )
    except (OSError, ValueError, RuntimeError):
        # These can carry paths or policy text. RuntimeError covers a resolve
        # loop and JSON nested past the recursion limit.
        raise Denied("DENIED") from None
    try:
        yield principal
    finally:
        os.close(slot)
