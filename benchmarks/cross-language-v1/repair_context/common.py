"""Shared bounded compiler execution, compiler identity and pinned token counts.

No network, provider, or model access. Tokenizers load only from the local
tiktoken cache through scripts/token_measurement.py, which refuses sockets.
"""

from __future__ import annotations

import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from typing import Any

HERE = pathlib.Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
sys.path.insert(0, str(REPO_ROOT / "scripts"))

from token_measurement import SUPPORTED_ENCODINGS, TokenizerUnavailable, load_tokenizer  # noqa: E402

MAX_OUTPUT_BYTES = 16 * 1024 * 1024  # compact wire and reconstructed-source limit
MAX_STDERR_BYTES = 64 * 1024
MAX_EXECUTABLE_BYTES = 512 * 1024 * 1024

# Approved tokenizer pins: the identities recorded in
# benchmarks/compact-semantic-projection-v2/local-token-measurements.json.
PINNED_TOKENIZERS = {
    "cl100k_base": "sha256:a86973639e26516c66f95cab5ff8b9f16ccdf898968ea6bcd89d3e54f2042f3f",
    "o200k_base": "sha256:4b1a9844f30e3055f22aa578137518c8529991e55c12c8d7e25a81010617ccab",
}
assert tuple(sorted(PINNED_TOKENIZERS)) == tuple(sorted(SUPPORTED_ENCODINGS))


class CheckedFailure(RuntimeError):
    """A refusal with a stable reason code; callers report it and exit nonzero."""

    def __init__(self, reason: str, detail: str) -> None:
        super().__init__(f"{reason}: {detail}")
        self.reason = reason
        self.detail = detail


def sha256(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


@dataclass(frozen=True)
class Completed:
    status: int
    stdout: bytes
    stderr: bytes


def _limit_child(cpu_seconds: int, memory_bytes: int):
    def apply() -> None:
        import resource
        for kind, wanted in ((resource.RLIMIT_CPU, cpu_seconds), (resource.RLIMIT_AS, memory_bytes)):
            soft, hard = resource.getrlimit(kind)
            limit = wanted if hard == resource.RLIM_INFINITY else min(wanted, hard)
            try:  # RLIMIT_AS is not enforced on every platform (notably macOS).
                resource.setrlimit(kind, (limit, hard))
            except (ValueError, OSError):
                pass
    return apply


def run(argv: list[str], cwd: pathlib.Path, *, timeout: float, cpu_seconds: int = 120,
        memory_bytes: int = 8 * 1024 * 1024 * 1024, max_stdout: int = MAX_OUTPUT_BYTES) -> Completed:
    """Run one compiler command with no stdin, a cleared environment, and bounded output."""
    env = {key: os.environ[key] for key in ("PATH", "TMPDIR", "LANG", "LC_ALL") if key in os.environ}
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        try:
            process = subprocess.Popen(
                argv, cwd=cwd, stdin=subprocess.DEVNULL, stdout=out, stderr=err, env=env,
                preexec_fn=_limit_child(cpu_seconds, memory_bytes),
            )
        except (OSError, subprocess.SubprocessError) as error:
            raise CheckedFailure("compiler_start_failed", str(error)) from error
        with process:
            try:
                status = process.wait(timeout=timeout)
            except subprocess.TimeoutExpired as error:
                process.kill()
                raise CheckedFailure("compiler_timeout", f"{argv[1:3]} exceeded {timeout:g}s") from error
        size = os.fstat(out.fileno()).st_size
        if size > max_stdout:
            raise CheckedFailure("output_limit", f"compiler stdout exceeds {max_stdout} bytes")
        out.seek(0)
        err.seek(0)
        return Completed(status, out.read(size), err.read(MAX_STDERR_BYTES))


def run_ok(argv: list[str], cwd: pathlib.Path, *, timeout: float) -> bytes:
    done = run(argv, cwd, timeout=timeout)
    if done.status != 0:
        raise CheckedFailure("compiler_failed", f"exit {done.status}: {done.stderr.decode('utf-8', 'replace')[:512]}")
    return done.stdout


def file_sha256(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    total = 0
    with path.open("rb") as handle:
        while chunk := handle.read(1024 * 1024):
            total += len(chunk)
            if total > MAX_EXECUTABLE_BYTES:
                raise CheckedFailure("executable_too_large", str(path))
            digest.update(chunk)
    return "sha256:" + digest.hexdigest()


def compiler_argv(path: pathlib.Path) -> list[str]:
    resolved = path.resolve()
    if not resolved.is_file() or not os.access(resolved, os.X_OK):
        raise CheckedFailure("compiler_not_executable", "--semaprax must name an executable file")
    return [str(resolved)]


def compiler_identity(argv: list[str], cwd: pathlib.Path, timeout: float) -> dict[str, Any]:
    """Bind version, build commit, executable bytes and the installed skill-bundle digest."""
    try:
        version = json.loads(run_ok([*argv, "version", "--json"], cwd, timeout=timeout))
        skill = json.loads(run_ok([*argv, "agent", "skill"], cwd, timeout=timeout))
    except json.JSONDecodeError as error:
        raise CheckedFailure("compiler_identity_malformed", str(error)) from error
    if not isinstance(version, dict) or not isinstance(version.get("version"), str):
        raise CheckedFailure("compiler_identity_malformed", "version --json lacks version")
    if not isinstance(skill, dict) or skill.get("schema") != "semaprax.agent-skill.v1" or not isinstance(skill.get("digest"), str):
        raise CheckedFailure("compiler_identity_malformed", "agent skill lacks a v1 digest")
    commit = version.get("commit")
    return {
        "version": version["version"],
        "commit": commit if isinstance(commit, str) else None,
        "executable_sha256": file_sha256(pathlib.Path(argv[-1])),
        "agent_skill_digest": skill["digest"],
    }


class TokenCounter:
    """Pinned local tokenizers with an in-process count memo keyed by exact bytes."""

    def __init__(self) -> None:
        self._encodings: dict[str, tuple[Any, dict[str, Any]] | CheckedFailure] = {}
        self._memo: dict[tuple[str, str, str], int] = {}
        self.memo_hits = 0

    def identity(self, name: str) -> dict[str, Any]:
        return self._load(name)[1]

    def _load(self, name: str) -> tuple[Any, dict[str, Any]]:
        if name not in PINNED_TOKENIZERS:
            raise CheckedFailure("unknown_tokenizer", f"`{name}` is not an approved tokenizer; approved: {', '.join(sorted(PINNED_TOKENIZERS))}")
        cached = self._encodings.get(name)
        if cached is None:
            try:
                encoding, metadata = load_tokenizer(name)
                if metadata["vocabulary_fingerprint"] != PINNED_TOKENIZERS[name]:
                    cached = CheckedFailure("tokenizer_fingerprint_mismatch", f"{name} differs from its pin")
                else:
                    cached = (encoding, metadata)
            except TokenizerUnavailable as error:
                cached = CheckedFailure("tokenizer_unavailable", str(error))
            self._encodings[name] = cached
        if isinstance(cached, CheckedFailure):
            raise cached
        return cached

    def count(self, data: bytes, name: str) -> int:
        encoding, metadata = self._load(name)
        key = (sha256(data), name, metadata["vocabulary_fingerprint"])
        if key in self._memo:
            self.memo_hits += 1
            return self._memo[key]
        tokens = len(encoding.encode(data.decode("utf-8"), disallowed_special=()))
        self._memo[key] = tokens
        return tokens


def max_rss_bytes(who: int) -> int:
    import resource
    value = resource.getrusage(who).ru_maxrss
    return value if sys.platform == "darwin" else value * 1024


class Stopwatch:
    def __enter__(self) -> "Stopwatch":
        self.start = time.perf_counter()
        return self

    def __exit__(self, *_: Any) -> None:
        self.seconds = time.perf_counter() - self.start


def write_new(path: pathlib.Path, data: bytes) -> None:
    """Create-only write; never replaces an existing file."""
    try:
        with path.open("xb") as handle:
            handle.write(data)
    except FileExistsError as error:
        raise CheckedFailure("output_exists", f"refusing to overwrite {path}") from error


def strict_json(data: bytes, label: str) -> Any:
    def no_duplicates(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
        result: dict[str, Any] = {}
        for key, value in pairs:
            if key in result:
                raise CheckedFailure("malformed_json", f"{label} has duplicate key `{key}`")
            result[key] = value
        return result
    try:
        return json.loads(data.decode("utf-8"), object_pairs_hook=no_duplicates)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise CheckedFailure("malformed_json", f"{label}: {error}") from error


def dumps(value: Any) -> bytes:
    return (json.dumps(value, sort_keys=True, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
