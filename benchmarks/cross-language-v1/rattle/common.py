"""Fail-closed primitives shared by qualification, recount and latency."""
from __future__ import annotations

import hashlib
import json
import math
import pathlib
import re

ARMS = ("semaprax", "rattle")
MAX_BYTES = 4 << 20
MAX_DEPTH = 128
MAX_DIGITS = 128
RATTLE_COMMIT = "3237c1496bb7566637d2bacf51c67d8c984d4e56"
SEMAPRAX_BASELINE = "6564903dd9403766048b794f196a21a1333908e1"
UNKNOWN = "unknown"      # a counter that was not observed for every attempt
UNDEFINED = "undefined"  # a ratio with zero independent acceptances
FIXTURE_LABEL = ("FIXTURE-ONLY: synthetic receipts; no SEMAPRAX or Rattle tool "
                 "was executed and no comparative claim is made")
EVIDENCE_CLASSES = ("fixture", "real")

_HEX40 = re.compile(r"^[0-9a-f]{40}$")
_HEX64 = re.compile(r"^[0-9a-f]{64}$")
_FORBIDDEN_KEYS = {"api_key", "apikey", "authorization", "cookie", "password",
                   "secret", "access_token", "refresh_token", "x-api-key"}
_SECRET_VALUE = re.compile(r"(\bsk-[A-Za-z0-9_-]{8,}|\bBearer\s+\S+|-----BEGIN [A-Z ]*PRIVATE KEY)")


class EvidenceError(Exception):
    """A stable, machine-readable refusal. Never converted into a pass."""

    def __init__(self, code: str, detail: str = "") -> None:
        super().__init__(f"{code}: {detail}" if detail else code)
        self.code = code


def require(condition: bool, code: str, detail: str = "") -> None:
    if not condition:
        raise EvidenceError(code, detail)


def is_hex40(value: object) -> bool:
    return isinstance(value, str) and bool(_HEX40.fullmatch(value))


def is_hex64(value: object) -> bool:
    return isinstance(value, str) and bool(_HEX64.fullmatch(value))


def canonical(obj: object) -> bytes:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"),
                      ensure_ascii=False, allow_nan=False).encode("utf-8") + b"\n"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _no_duplicate_keys(pairs):
    out = {}
    for key, value in pairs:
        require(key not in out, "duplicate_json_key")
        out[key] = value
    return out


def _reject_constant(name):
    raise EvidenceError("non_finite_number", name)


def _integer(text):
    require(len(text.lstrip("-")) <= MAX_DIGITS, "integer_too_long")
    return int(text)


def _decimal(text):
    number = float(text)
    require(math.isfinite(number), "non_finite_number")
    return number


def parse(data: bytes) -> object:
    require(len(data) <= MAX_BYTES, "input_too_large")
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise EvidenceError("not_utf8", str(exc)) from None
    try:
        obj = json.loads(text, object_pairs_hook=_no_duplicate_keys, parse_int=_integer,
                         parse_float=_decimal, parse_constant=_reject_constant)
    except RecursionError:
        raise EvidenceError("json_too_deep") from None
    except json.JSONDecodeError as exc:
        raise EvidenceError("malformed_json", str(exc)) from None
    check_redacted(obj)
    return obj


def receipt_bytes(path: str | pathlib.Path) -> bytes:
    """Keep the original bytes for readers that replay a file's contents."""
    p = pathlib.Path(path)
    require(p.is_file() and not p.is_symlink(), "input_not_regular_file", str(p))
    try:
        with p.open("rb") as stream:
            data = stream.read(MAX_BYTES + 1)
    except OSError:
        raise EvidenceError("input_read_failed") from None
    require(len(data) <= MAX_BYTES, "input_too_large")
    return data


def load(path: str | pathlib.Path) -> tuple[object, str]:
    """Return the parsed document and the SHA-256 of its exact bytes."""
    data = receipt_bytes(path)
    return parse(data), sha256(data)


def has_fixture_marker(value: object) -> bool:
    """Catch relabeled built-in examples. Evidence provenance still requires review."""
    if isinstance(value, dict):
        return any(has_fixture_marker(v) for v in value.values())
    if isinstance(value, list):
        return any(has_fixture_marker(v) for v in value)
    if isinstance(value, str):
        return value.strip().casefold().startswith(("fixture:", "fixture-", "/fixture/", "not-executed"))
    return False


def check_redacted(obj: object, where: str = "$", depth: int = 0) -> None:
    require(depth <= MAX_DEPTH, "json_too_deep")
    if isinstance(obj, dict):
        for key, value in obj.items():
            _unicode(key)
            require(key.lower() not in _FORBIDDEN_KEYS, "unredacted_secret_key", f"{where}.{key}")
            check_redacted(value, f"{where}.{key}", depth + 1)
    elif isinstance(obj, list):
        for i, value in enumerate(obj):
            check_redacted(value, f"{where}[{i}]", depth + 1)
    elif isinstance(obj, str):
        _unicode(obj)
        require(not _SECRET_VALUE.search(obj), "unredacted_secret_value", where)


def _unicode(text: str) -> None:
    try:
        text.encode("utf-8")
    except UnicodeEncodeError:
        raise EvidenceError("invalid_unicode_scalar") from None


def expect_dict(obj: object, required: tuple[str, ...], where: str) -> dict:
    require(isinstance(obj, dict), "expected_object", where)
    missing = [k for k in required if k not in obj]
    require(not missing, "missing_field", f"{where}: {', '.join(missing)}")
    return obj


def nonneg_int_or_none(value: object, where: str) -> int | None:
    if value is None:
        return None
    require(isinstance(value, int) and not isinstance(value, bool) and value >= 0,
            "expected_nonnegative_integer_or_null", where)
    return value


def evidence_label(evidence_class: str) -> str:
    require(evidence_class in EVIDENCE_CLASSES, "unknown_evidence_class", str(evidence_class))
    return FIXTURE_LABEL if evidence_class == "fixture" else "REAL-TRIAL receipts"
