"""Fixed SEMAPRAX syntax substitutions for the opt-in S transport, version 1."""

MAX_SOURCE = 256 * 1024
_RESERVED = bytes(range(9)) + b"\x0b\x0c" + bytes(range(14, 32)) + b"\x7f"

# Both keys and substitution order are wire format. These are literal byte
# sequences even in comments and strings. No phrase contains a reserved key.
_TABLE = (
    (b"\x01", b"module "),
    (b"\x02", b'@id("'),
    (b"\x03", b'")\nfn '),
    (b"\x04", b") -> i64\n{\n    "),
    (b"\x05", b": i64"),
    (b"\x06", b"    requires "),
    (b"\x07", b"    ensures "),
    (b"\x08", b"    uses { "),
    (b"\x0e", b"permit { "),
    (b"\x0f", b"process.stdout.write"),
    (b"\x10", b"process.args.read"),
    (b"\x11", b"process.stdin.read"),
    (b"\x12", b") -> i64"),
    (b"\x13", b") -> "),
    (b"\x14", b": usize"),
    (b"\x15", b": bool"),
    (b"\x16", b": string"),
    (b"\x17", b": borrow str"),
    (b"\x18", b": own "),
    (b"\x19", b"fn "),
    (b"\x1a", b"    let mut "),
    (b"\x1b", b"    let "),
    (b"\x1c", b"\n{\n"),
    (b"\x1d", b"\n}\n"),
    (b"\x1e", b"    decreases "),
    (b"\x1f", b" } else { "),
    (b"\x7f", b"result == "),
)


def pack(source: bytes) -> bytes | None:
    """Return None when the caller must use a different transport."""
    if type(source) is not bytes or len(source) > MAX_SOURCE:
        return None
    if source.translate(None, _RESERVED) != source:
        return None
    try:
        source.decode("utf-8")
    except UnicodeDecodeError:
        return None
    for key, phrase in _TABLE:
        source = source.replace(phrase, key)
    return source


def unpack(payload: bytes) -> bytes:
    """Expand only canonical packets, bounding each allocation before replacing."""
    if type(payload) is not bytes or len(payload) > MAX_SOURCE:
        raise ValueError("invalid syntax payload")
    source = payload
    for key, phrase in _TABLE:
        if len(source) + source.count(key) * (len(phrase) - 1) > MAX_SOURCE:
            raise ValueError("expanded syntax source too large")
        source = source.replace(key, phrase)
    # This also checks UTF-8 and rejects unused control bytes.
    if pack(source) != payload:
        raise ValueError("invalid or noncanonical syntax payload")
    return source
