"""Fail-closed primitives: stable refusals, exact digests, strict JSON, held bytes."""
from __future__ import annotations

import hashlib
import json
import pathlib

MAX_INPUT_BYTES = 32 * 1024 * 1024
REVIEW_DOMAIN = b"semaprax.boundary-review.v1\0"


class ReviewRefusal(Exception):
    """A stable, machine-readable refusal. Never converted into a pass."""

    def __init__(self, code: str, detail: str = "") -> None:
        super().__init__(f"{code}: {detail}" if detail else code)
        self.code = code
        self.detail = detail


def require(condition: object, code: str, detail: str = "") -> None:
    if not condition:
        raise ReviewRefusal(code, detail)


def sha256(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


def canonical(obj: object) -> bytes:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"),
                      ensure_ascii=False, allow_nan=False).encode("utf-8")


def digest_of(obj: object) -> str:
    data = canonical(obj)
    return "sha256:" + hashlib.sha256(
        REVIEW_DOMAIN + len(data).to_bytes(8, "little") + data).hexdigest()


def _no_duplicates(pairs):
    out = {}
    for key, value in pairs:
        require(key not in out, "duplicate_json_key", key)
        out[key] = value
    return out


def _no_constant(name):
    raise ReviewRefusal("non_finite_json_number", name)


def parse_json(data: bytes, where: str) -> object:
    require(len(data) <= MAX_INPUT_BYTES, "input_too_large", where)
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        raise ReviewRefusal("input_not_utf8", where) from None
    try:
        return json.loads(text, object_pairs_hook=_no_duplicates,
                          parse_constant=_no_constant)
    except json.JSONDecodeError as exc:
        raise ReviewRefusal("malformed_json", f"{where}: {exc}") from None


def read_held(path: str | pathlib.Path) -> bytes:
    """Read one regular, non-symlink file of bounded size."""
    p = pathlib.Path(path)
    require(p.is_file() and not p.is_symlink(), "input_not_regular_file", str(p))
    data = p.read_bytes()
    require(len(data) <= MAX_INPUT_BYTES, "input_too_large", str(p))
    return data


def expect_keys(obj: object, keys: tuple[str, ...], where: str) -> dict:
    require(isinstance(obj, dict), "expected_object", where)
    missing = [k for k in keys if k not in obj]
    require(not missing, "missing_field", f"{where}: {', '.join(missing)}")
    return obj  # type: ignore[return-value]
