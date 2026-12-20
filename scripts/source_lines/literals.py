"""Offline literal dictionary transport for UTF-8 source bytes."""

import hashlib
import json
import re
from collections import Counter

MAX_SOURCE = 1_000_000
MAX_HEADER = 16_384
MAX_PACKET = MAX_SOURCE + MAX_HEADER + 1
MAX_KEYS = 24
MINE_BYTES = 65_536
# Printable uncommon characters first, then ASCII controls excluding whitespace.
_KEYS = b"`~^$|\\" + bytes(range(1, 9)) + bytes(range(14, 32)) + b"\x7f"
_CHUNKS = re.compile(r"[A-Za-z_][A-Za-z_0-9]*|[0-9]+|\s+|[^A-Za-z_0-9\s]+")


def _json(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def _header(source, entries):
    return _json(
        ["source-literals-v1", len(source), hashlib.sha256(source).hexdigest(), entries]
    )


def pack(source: bytes) -> bytes | None:
    if not isinstance(source, bytes) or len(source) > MAX_SOURCE:
        raise ValueError("invalid source length")
    source.decode("utf-8")
    available = [key for key in _KEYS if key not in source][:MAX_KEYS]
    if not available:
        return None
    # The prefix ends on a UTF-8 boundary. Candidate count and size are bounded.
    prefix = source[:MINE_BYTES].decode("utf-8", errors="ignore")
    chunks = [m.group() for m in _CHUNKS.finditer(prefix)]
    counts = Counter()
    for i in range(len(chunks)):
        candidate = ""
        for chunk in chunks[i : i + 8]:
            candidate += chunk
            encoded = candidate.encode("utf-8")
            if len(encoded) > 80:
                break
            if len(encoded) >= 8:
                counts[candidate] += 1
    ranked = sorted(
        (s for s, n in counts.items() if n >= 2),
        key=lambda s: (-(len(s.encode("utf-8")) - 1) * (counts[s] - 1), s),
    )[:256]
    body = source
    entries = []
    for literal in ranked:
        if len(entries) == len(available):
            break
        data = literal.encode("utf-8")
        occurrences = body.count(data)
        # Allow for JSON entry overhead, including escaped characters.
        if occurrences < 2 or occurrences * (len(data) - 1) <= len(_json(literal)) + 8:
            continue
        key = available[len(entries)]
        body = body.replace(data, bytes([key]))
        entries.append([chr(key), literal])
    if not entries:
        return None
    header = _header(source, entries)
    if len(header) > MAX_HEADER:
        return None
    return header + b"\n" + body


def unpack(packet: bytes) -> bytes:
    if not isinstance(packet, bytes) or len(packet) > MAX_PACKET:
        raise ValueError("invalid packet length")
    try:
        header, body = packet.split(b"\n", 1)
        if len(header) > MAX_HEADER:
            raise ValueError("header too large")
        value = json.loads(header.decode("utf-8"))
        if _json(value) != header:
            raise ValueError("noncanonical header")
        if (
            not isinstance(value, list)
            or len(value) != 4
            or value[0] != "source-literals-v1"
        ):
            raise ValueError("invalid envelope")
        _, size, digest, entries = value
        if (
            type(size) is not int
            or not 0 <= size <= MAX_SOURCE
            or not isinstance(digest, str)
            or not re.fullmatch("[0-9a-f]{64}", digest)
            or not isinstance(entries, list)
            or not 1 <= len(entries) <= MAX_KEYS
        ):
            raise ValueError("invalid metadata")
        mapping = {}
        for entry in entries:
            if (
                not isinstance(entry, list)
                or len(entry) != 2
                or not isinstance(entry[0], str)
                or len(entry[0]) != 1
                or ord(entry[0]) not in _KEYS
                or not isinstance(entry[1], str)
            ):
                raise ValueError("invalid entry")
            key = ord(entry[0])
            literal = entry[1].encode("utf-8")
            if key in mapping or not 8 <= len(literal) <= 80:
                raise ValueError("invalid literal")
            mapping[key] = literal
        if any(key in literal for literal in mapping.values() for key in mapping):
            raise ValueError("recursive placeholder")
        body.decode("utf-8")
        out = bytearray()
        used = set()
        for byte in body:
            literal = mapping.get(byte)
            if literal is None:
                if len(out) == size:
                    raise ValueError("length exceeded")
                out.append(byte)
            else:
                used.add(byte)
                if len(literal) > size - len(out):
                    raise ValueError("length exceeded")
                out.extend(literal)
        result = bytes(out)
        if (
            len(used) != len(mapping)
            or len(result) != size
            or hashlib.sha256(result).hexdigest() != digest
        ):
            raise ValueError("digest, length, or dictionary mismatch")
        result.decode("utf-8")
        return result
    except (UnicodeError, json.JSONDecodeError, RecursionError, OverflowError) as exc:
        raise ValueError("invalid packet") from exc
