"""Replay ordered edits measured in the original UTF-8 source bytes."""


class InverseError(ValueError):
    """The recorded edit cannot be applied to the advertised source."""


def replay(data, edits):
    """Apply (start, end, previous text, expected current text or None) edits."""
    restored = bytearray()
    cursor = 0
    for start, end, previous, expected in edits:
        if type(start) is not int or type(end) is not int or not cursor <= start <= end <= len(data):
            raise InverseError("invalid inverse byte range")
        if not isinstance(previous, str) or (expected is not None and not isinstance(expected, str)):
            raise InverseError("inverse edit requires text")

        retained = data[cursor:start]
        current = data[start:end]
        # A nonempty span must be complete UTF-8. An empty span can only
        # follow a complete retained or replaced span ending at its offset.
        retained.decode()
        current.decode()
        if expected is not None and current != expected.encode():
            raise InverseError("inverse current bytes differ")
        restored.extend(retained)
        restored.extend(previous.encode())
        cursor = end
    restored.extend(data[cursor:])
    return bytes(restored)
