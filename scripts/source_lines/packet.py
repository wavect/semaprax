"""Bounded, deterministic UTF-8 source transport; no language parsing involved."""

import hashlib
import json
import re

MAX_SOURCE = 1_000_000
MAX_PACKET = 6_100_000
MAX_LINES = 100_000
MAX_NUMBER = 999_999_999
_DIGITS = re.compile(r"[0-9]+")


def _encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def _frame(source, body):
    return _encode(
        ["source-lines-v1", len(source), hashlib.sha256(source).hexdigest(), body]
    )


def _shape(line):
    matches = []
    for match in _DIGITS.finditer(line):
        matches.append(match)
        if len(matches) > 64:
            return None
    if not matches:
        return None
    segments = []
    pos = 0
    for match in matches:
        segments.append(line[pos : match.start()])
        pos = match.end()
    segments.append(line[pos:])
    return segments, [m.group() for m in matches]


def _template(first, second):
    if not first or not second or first[0] != second[0]:
        return None
    a, b = first[1], second[1]
    changed = [i for i in range(len(a)) if a[i] != b[i]]
    if not changed:
        changed = [0]
    start, end = a[changed[0]], b[changed[0]]
    if any(len(n) > 9 or (len(n) > 1 and n[0] == "0") for n in (start, end)):
        return None
    if any(a[i] != start or b[i] != end for i in changed):
        return None
    selected = set(changed)
    parts = []
    current = first[0][0]
    for i, number in enumerate(a):
        if i in selected:
            parts.append(current)
            current = first[0][i + 1]
        else:
            current += number + first[0][i + 1]
    parts.append(current)
    return parts, int(start), int(end) - int(start), selected


def _matches(shape, first, selected, expected):
    if not 0 <= expected <= MAX_NUMBER or not shape or shape[0] != first[0]:
        return False
    number = str(expected)
    return all(
        value == (number if i in selected else first[1][i])
        for i, value in enumerate(shape[1])
    )


def pack(source: bytes, counter, tokenizer: str) -> bytes:
    if not isinstance(source, bytes) or len(source) > MAX_SOURCE:
        raise ValueError("invalid source length")
    text = source.decode("utf-8")
    lines = text.splitlines(keepends=True)
    if len(lines) > MAX_LINES:
        raise ValueError("too many lines")
    raw = _frame(source, [["r", text]])
    body = []
    i = 0
    pending = []
    while i < len(lines):
        first = _shape(lines[i])
        second = _shape(lines[i + 1]) if i + 1 < len(lines) else None
        template = _template(first, second)
        if template:
            parts, start, step, selected = template
            j = i + 2
            while j < len(lines):
                nxt = _shape(lines[j])
                if not _matches(nxt, first, selected, start + step * (j - i)):
                    break
                j += 1
            if pending:
                body.append(["r", "".join(pending)])
                pending.clear()
            body.append(["t", parts, start, step, j - i])
            i = j
        else:
            pending.append(lines[i])
            i += 1
    if pending:
        body.append(["r", "".join(pending)])
    candidate = _frame(source, body)
    return (
        candidate
        if len(candidate) <= MAX_PACKET
        and counter.count(candidate, tokenizer) < counter.count(raw, tokenizer)
        else raw
    )


def _integer(value):
    return type(value) is int


def unpack(packet: bytes) -> bytes:
    if not isinstance(packet, bytes) or len(packet) > MAX_PACKET:
        raise ValueError("invalid packet length")
    try:
        value = json.loads(packet.decode("utf-8"))
        if _encode(value) != packet:
            raise ValueError("noncanonical packet")
        if (
            not isinstance(value, list)
            or len(value) != 4
            or value[0] != "source-lines-v1"
        ):
            raise ValueError("invalid envelope")
        _, size, digest, body = value
        if (
            not _integer(size)
            or not 0 <= size <= MAX_SOURCE
            or not isinstance(digest, str)
            or not re.fullmatch("[0-9a-f]{64}", digest)
        ):
            raise ValueError("invalid metadata")
        if not isinstance(body, list) or len(body) > MAX_LINES:
            raise ValueError("invalid body")
        output = bytearray()
        work = 0
        for item in body:
            if not isinstance(item, list) or not item:
                raise ValueError("invalid item")
            if item[0] == "r" and len(item) == 2 and isinstance(item[1], str):
                chunk = item[1].encode("utf-8")
                work += 1
                if len(chunk) > size - len(output):
                    raise ValueError("length exceeded")
                output.extend(chunk)
            elif item[0] == "t" and len(item) == 5:
                _, parts, start, step, count = item
                if (
                    not isinstance(parts, list)
                    or not 2 <= len(parts) <= 65
                    or any(not isinstance(p, str) for p in parts)
                    or any(not part for part in parts[1:-1])
                    or any(
                        (parts[i] and parts[i][-1] in "0123456789")
                        or (parts[i + 1] and parts[i + 1][0] in "0123456789")
                        for i in range(len(parts) - 1)
                    )
                    or not all(_integer(n) for n in (start, step, count))
                    or not 2 <= count <= MAX_LINES
                    or not 0 <= start <= MAX_NUMBER
                    or not -MAX_NUMBER <= step <= MAX_NUMBER
                    or not 0 <= start + step * (count - 1) <= MAX_NUMBER
                ):
                    raise ValueError("invalid template")
                work += count
                if work > MAX_LINES:
                    raise ValueError("work exceeded")
                # Bound expansion before constructing any repeated strings.
                part_bytes = [p.encode("utf-8") for p in parts]
                fixed = sum(map(len, part_bytes))
                if count * (fixed + len(parts) - 1) > size - len(output):
                    raise ValueError("length exceeded")
                for n in range(count):
                    number = str(start + step * n).encode("ascii")
                    if fixed + len(number) * (len(parts) - 1) > size - len(output):
                        raise ValueError("length exceeded")
                    output.extend(number.join(part_bytes))
            else:
                raise ValueError("unknown item")
            if work > MAX_LINES:
                raise ValueError("work exceeded")
        result = bytes(output)
        if len(result) != size or hashlib.sha256(result).hexdigest() != digest:
            raise ValueError("digest or length mismatch")
        result.decode("utf-8")
        return result
    except (UnicodeError, json.JSONDecodeError, RecursionError, OverflowError) as exc:
        raise ValueError("invalid packet") from exc
