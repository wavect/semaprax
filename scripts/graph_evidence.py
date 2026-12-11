"""Command execution and wire encoding for local graph workflow evidence."""

import hashlib
import json
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parent.parent


class EvidenceError(Exception):
    """A condition that prevents an honest evidence artifact."""


def run(arguments, *, env=None, combine=False, timeout=60):
    try:
        return subprocess.run(
            arguments,
            cwd=ROOT,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT if combine else subprocess.PIPE,
            check=False,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as error:
        raise EvidenceError(f"command exceeded its {timeout}-second bound: {arguments[0]}") from error


def require_command(arguments, label):
    completed = run(arguments)
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout).decode("utf-8", "replace").strip()
        raise EvidenceError(f"cannot determine {label}: {detail}")
    try:
        value = completed.stdout.decode("utf-8", "strict").strip()
    except UnicodeDecodeError as error:
        raise EvidenceError(f"{label} is not UTF-8") from error
    if not value:
        raise EvidenceError(f"{label} is empty")
    return value


def sha256(body):
    return "sha256:" + hashlib.sha256(body).hexdigest()


def canonical(value):
    return json.dumps(
        value, ensure_ascii=False, allow_nan=False, sort_keys=True, separators=(",", ":")
    ).encode("utf-8")
