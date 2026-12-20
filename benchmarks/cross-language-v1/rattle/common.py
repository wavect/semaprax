"""Fail-closed primitives shared by qualification, recount and latency."""
from __future__ import annotations

import hashlib
import json
import pathlib
import re

ARMS = ("semaprax", "rattle")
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
    return isinstance(value, str) and bool(_HEX40.match(value))


def is_hex64(value: object) -> bool:
    return isinstance(value, str) and bool(_HEX64.match(value))


def canonical(obj: object) -> bytes:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"),
                      ensure_ascii=False, allow_nan=False).encode("utf-8") + b"\n"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _no_duplicate_keys(pairs):
    out = {}
    for key, value in pairs:
        require(key not in out, "duplicate_json_key", key)
        out[key] = value
    return out


def _reject_constant(name):
    raise EvidenceError("non_finite_number", name)


def parse(data: bytes) -> object:
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise EvidenceError("not_utf8", str(exc)) from None
    try:
        obj = json.loads(text, object_pairs_hook=_no_duplicate_keys,
                         parse_constant=_reject_constant)
    except json.JSONDecodeError as exc:
        raise EvidenceError("malformed_json", str(exc)) from None
    check_redacted(obj)
    return obj


def load(path: str | pathlib.Path) -> tuple[object, str]:
    """Return the parsed document and the SHA-256 of its exact bytes."""
    p = pathlib.Path(path)
    require(p.is_file() and not p.is_symlink(), "input_not_regular_file", str(p))
    data = p.read_bytes()
    return parse(data), sha256(data)


def check_redacted(obj: object, where: str = "$") -> None:
    if isinstance(obj, dict):
        for key, value in obj.items():
            require(key.lower() not in _FORBIDDEN_KEYS, "unredacted_secret_key", f"{where}.{key}")
            check_redacted(value, f"{where}.{key}")
    elif isinstance(obj, list):
        for i, value in enumerate(obj):
            check_redacted(value, f"{where}[{i}]")
    elif isinstance(obj, str):
        require(not _SECRET_VALUE.search(obj), "unredacted_secret_value", where)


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
