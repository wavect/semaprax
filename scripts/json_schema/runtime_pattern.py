"""Encode bounded pattern DFAs as self-contained runtime plan data."""

from struct import pack

from letter_bounds import BOUNDS


def encode(machine):
    """Encode rows and, only when needed, the pinned Unicode Letter bounds."""
    bounds = BOUNDS if machine.letters else ()
    data = bytearray(b"\0\0")
    data.extend(pack(">BBH", len(machine.rows), int(machine.letters), len(bounds)))
    for index, row in enumerate(machine.rows):
        data.extend(pack(">HB", len(row), int(index in machine.accept)))
        for upper, dest in row:
            data.extend(upper.to_bytes(3, "big"))
            data.append(dest)
    for bound in bounds:
        data.extend(bound.to_bytes(3, "big"))
    if len(data) > 65535:
        raise ValueError("pattern encoding exceeds plan limit")
    data[:2] = pack(">H", len(data))
    return bytes(data)
