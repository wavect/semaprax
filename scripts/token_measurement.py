"""Offline exact-text token measurement shared by compact-projection tools.

The module deliberately accepts bytes, validates their UTF-8 boundary, and
uses only locally cached tiktoken assets.  It has no model-name lookup,
network fallback, billing, or telemetry surface.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
from pathlib import Path
import stat
from types import FunctionType
from typing import Any


SUPPORTED_ENCODINGS = ("cl100k_base", "o200k_base")


class TokenizerUnavailable(RuntimeError):
    """The requested local tokenizer package or asset is unavailable."""


def sha256(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


def tokenizer_fingerprint(encoding: Any) -> str:
    ranks = getattr(encoding, "_mergeable_ranks", None)
    specials = getattr(encoding, "_special_tokens", None)
    pat_str = getattr(encoding, "_pat_str", None)
    if ranks is None or specials is None or pat_str is None:
        raise TokenizerUnavailable(f"encoding {encoding.name} does not expose stable rank tables")
    def compact_json(value: Any) -> bytes:
        return json.dumps(value, separators=(",", ":"), ensure_ascii=True).encode("ascii")

    # Hash the same JSON array used in published receipts. Only the sorted
    # keys span the full vocabulary; encode rank rows in batches.
    digest = hashlib.sha256(b"[" + compact_json(pat_str) + b",[")
    keys = sorted(ranks)
    batch_size = 1024
    for start in range(0, len(keys), batch_size):
        batch = keys[start:start + batch_size]
        rows = [[key.hex(), int(ranks[key])] for key in batch]
        if start:
            digest.update(b",")
        digest.update(compact_json(rows)[1:-1])  # omit this batch's array brackets
    special_rows = [[key, int(value)] for key, value in sorted(specials.items())]
    digest.update(b"]," + compact_json(special_rows) + b"]")
    return "sha256:" + digest.hexdigest()


# Cache filename, exact byte length and SHA-256 of each public BPE asset.
# The same asset hashes appear in tiktoken 0.12.0's openai_public constructors.
_ASSETS = {
    "cl100k_base": (
        "9b5ad71b2ce5302211f9c61530b329a4922fc6a4", 1681126,
        "223921b76ee99bde995b7ff738513eef100fb51d18c93597a113bcffe865b2a7",
    ),
    "o200k_base": (
        "fb374d419588a4632f3f557e76b4b70aebbca790", 3613922,
        "446a9538cb6c348e3516120d7c08b09f57c36495e2acfffe59a5bf8b0cfb1a2d",
    ),
}


def _cache_dir() -> Path:
    for key in ("TIKTOKEN_CACHE_DIR", "DATA_GYM_CACHE_DIR"):
        if key in os.environ:
            if not os.environ[key]:
                raise TokenizerUnavailable("tokenizer caching disabled")
            return Path(os.environ[key])
    # Mirror the usual local temp location without tempfile's write probe.
    root = next((os.environ[k] for k in ("TMPDIR", "TEMP", "TMP") if os.environ.get(k)), "/tmp")
    return Path(root) / "data-gym-cache"


def _asset(name: str) -> bytes:
    filename, size, digest = _ASSETS[name]
    path = _cache_dir() / filename
    before = path.lstat()
    if not stat.S_ISREG(before.st_mode) or before.st_size != size:
        raise TokenizerUnavailable(f"invalid local tokenizer file for {name}")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        current = os.fstat(stream.fileno())
        if not stat.S_ISREG(current.st_mode) or not os.path.samestat(before, current):
            raise TokenizerUnavailable(f"changed tokenizer file for {name}")
        data = stream.read(size + 1)
    after = path.lstat()
    if (not os.path.samestat(before, after) or before.st_size != after.st_size
            or before.st_mtime_ns != after.st_mtime_ns or before.st_ctime_ns != after.st_ctime_ns):
        raise TokenizerUnavailable(f"changed tokenizer file for {name}")
    if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
        raise TokenizerUnavailable(f"invalid tokenizer bytes for {name}")
    return data


def _encoding(name, data, tiktoken, public):
    # Reuse the trusted package's regex and special-token definitions without
    # its registry, URL loader, cache repair, or a process-wide monkeypatch.
    # This constructor sees only string constants and the checked snapshot.
    def ranks(path, expected_hash):
        if expected_hash != _ASSETS[name][2] or not path.endswith("/" + name + ".tiktoken"):
            raise TokenizerUnavailable(f"unexpected tokenizer definition for {name}")
        return {base64.b64decode(token, validate=True): int(rank)
                for token, rank in (line.split() for line in data.splitlines() if line)}

    namespace = {k: v for k, v in vars(public).items() if k.isupper() and type(v) is str}
    namespace.update(__builtins__={}, load_tiktoken_bpe=ranks)
    constructor = FunctionType(getattr(public, name).__code__, namespace)
    return tiktoken.Encoding(**constructor())


def load_tokenizer(name: str) -> tuple[Any, dict[str, Any]]:
    """Construct an encoding only from the verified bytes of a local cache file."""
    if name not in SUPPORTED_ENCODINGS:
        raise TokenizerUnavailable(
            f"unsupported measurement tokenizer `{name}`; supported: {', '.join(SUPPORTED_ENCODINGS)}"
        )
    try:
        data = _asset(name)
        import tiktoken
        from tiktoken_ext import openai_public

        encoding = _encoding(name, data, tiktoken, openai_public)
    except ImportError as error:
        raise TokenizerUnavailable("tiktoken is required and must already be installed") from error
    except Exception as error:
        raise TokenizerUnavailable(f"cached tokenizer asset unavailable for {name}: {error}") from error
    return encoding, {
        "name": name,
        "package_version": getattr(tiktoken, "__version__", "unknown"),
        "vocabulary_size": encoding.n_vocab,
        "vocabulary_fingerprint": tokenizer_fingerprint(encoding),
    }


def measure_utf8(data: bytes, tokenizer_name: str) -> tuple[int, dict[str, Any]]:
    """Count exactly the supplied UTF-8 bytes with special tokens disabled."""
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as error:
        raise ValueError("token measurement input must be UTF-8") from error
    encoding, metadata = load_tokenizer(tokenizer_name)
    return len(encoding.encode(text, disallowed_special=())), metadata


def tokenize_all(payloads: dict[str, bytes]) -> dict[str, dict[str, Any]]:
    """Preserve the benchmark's v1 output shape for both supported encodings."""
    result: dict[str, dict[str, Any]] = {}
    for name in SUPPORTED_ENCODINGS:
        encoding, metadata = load_tokenizer(name)
        tokens = {}
        for label, data in payloads.items():
            try:
                text = data.decode("utf-8")
            except UnicodeDecodeError as error:
                raise ValueError(f"payload `{label}` must be UTF-8 for token measurement") from error
            tokens[label] = len(encoding.encode(text, disallowed_special=()))
        result[name] = {
            "version": metadata["package_version"],
            "encoding": name,
            "vocab_size": metadata["vocabulary_size"],
            "vocab_fingerprint": metadata["vocabulary_fingerprint"],
            "tokens": tokens,
        }
    return result
