"""Refuse further work until the previous invocation is known to be reclaimed.

A marker file exists from before the runner starts until its teardown is
confirmed. The runner inherits a lock on that file, so a runner that outlives
its server stays visible. Run this file as a command to recover. It inspects
and clears the marker, and never removes a VM or a scratch directory.
"""

from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import re
import signal
import sys

# -I omits the script directory. Only import from this operator-owned checkout.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import grants
import run

EXITS = {"ok": 0, "refused": 1, "error": 2}


class Guard:
    """Settled until a runner exists, then unsettled until teardown is confirmed."""

    def __init__(self, root, descriptor):
        self.root = root
        self.descriptor = descriptor
        self.settled = True

    def launched(self):
        self.settled = False

    def finish(self, output, returncode):
        self.settled = reclaimed(output, returncode) and not scratch(self.root)


def scratch(root):
    return any(name.startswith("spx-") for name in os.listdir(root))


def reclaimed(output, returncode):
    """Whether a runner that has exited left no VM behind, by its own account."""
    if not output:
        # The runner handles SIGTERM before it stages or creates anything, so
        # only a runner that had not begun can die from it without a receipt.
        return returncode == -signal.SIGTERM
    try:
        receipt = run.decode(output)
        return (
            isinstance(receipt, dict)
            and receipt["schema"] == "semaprax.isolated.v1"
            and receipt["code"] != "TEARDOWN"
            and type(receipt["removed"]) is bool
            and (receipt["removed"] or receipt["status"] != "ok")
            # A late SIGTERM can hit interpreter exit, after the receipt.
            and returncode in (EXITS[receipt["status"]], -signal.SIGTERM)
        )
    except (ValueError, KeyError, TypeError, RecursionError, run.Fault):
        return False


def _clear(root):
    os.unlink(grants.MARKER, dir_fd=root)
    os.fsync(root)


@contextmanager
def guard(state):
    """Arm the marker. The caller holds the slot until this context exits."""
    try:
        root = grants._open_state(state)
    except (ValueError, RuntimeError):
        raise OSError("state") from None
    try:
        marker = os.open(
            grants.MARKER,
            os.O_RDWR | os.O_CREAT | os.O_EXCL | grants.OPEN,
            0o600,
            dir_fd=root,
        )
        try:
            fcntl.flock(marker, fcntl.LOCK_EX | fcntl.LOCK_NB)
            grants._sync(root, marker)
            active = Guard(root, marker)
            try:
                yield active
            finally:
                if active.settled:
                    _clear(root)
        finally:
            os.close(marker)
    finally:
        os.close(root)


def _recover(root):
    slot = grants._lock(root)
    try:
        try:
            marker = os.open(grants.MARKER, os.O_RDWR | grants.OPEN, dir_fd=root)
        except FileNotFoundError:
            return "CLEAN"
        try:
            grants._regular(marker)
            try:
                fcntl.flock(marker, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return "RUNNER_ACTIVE"
            if scratch(root):
                return "SCRATCH_PRESENT"
            try:
                listing = run.Budget(10).cli("list", "--all", "--quiet")
            except (run.Fault, OSError):
                return "INSPECTION_FAILED"
            # The failed runner's VM name may be lost, so any runner VM blocks.
            if any(
                re.fullmatch(rb"spx-[0-9a-f]{32}", name.strip())
                for name in listing.splitlines()
            ):
                return "VM_PRESENT"
            _clear(root)
            return "RECOVERED"
        finally:
            os.close(marker)
    finally:
        os.close(slot)


def recover(state):
    """Return one constant. Only RECOVERED has changed anything."""
    try:
        root = grants._open_state(state)
        try:
            return _recover(root)
        finally:
            os.close(root)
    except grants.Denied as exc:
        return str(exc)
    except (OSError, ValueError, RuntimeError):
        return "INVALID_STATE"


def main():
    parser = run.Options(allow_abbrev=False)
    parser.add_argument("--state", required=True)
    try:
        code = recover(Path(parser.parse_args().state))
    except run.Refused:
        code = "ARGUMENTS"
    print(json.dumps({"code": code}))
    return 0 if code in ("CLEAN", "RECOVERED") else 1


if __name__ == "__main__":
    sys.exit(main())
