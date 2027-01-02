"""Render validated package assets as one deterministic SEMAPRAX library.

Bytes are packed little-endian into i64 words, selected by a scalar match.
The public scalar Web profile refuses `[u8; N]` bodies, and Core
Wasm would store a whole array again on every indexed read. This form uses only
scalars, so the interpreter, native C11 and the Web share one source.

The publisher checks the canonical source retained by the compiler.
"""

import hashlib
import re

MAX_ASSETS = 16
MAX_ASSET = 4096
MAX_TOTAL = 8192
MAX_STABLE_ID = 128
WORD_BYTES = 8

PACKAGE = re.compile(r"[a-z][a-z0-9_]*(?:\.[a-z][a-z0-9_]*)*")
NAME = re.compile(r"[a-z][a-z0-9_]{0,31}")


def _check(package, assets):
    if not isinstance(package, str) or not PACKAGE.fullmatch(package):
        raise ValueError("package must be a lowercase dotted module name")
    if not isinstance(assets, dict) or not 1 <= len(assets) <= MAX_ASSETS:
        raise ValueError(f"expected 1..={MAX_ASSETS} assets")
    total = 0
    for name, data in assets.items():
        if not isinstance(name, str) or not NAME.fullmatch(name):
            raise ValueError("invalid logical asset name")
        if not isinstance(data, bytes) or len(data) > MAX_ASSET:
            raise ValueError(f"asset {name} must be at most {MAX_ASSET} bytes")
        total += len(data)
    if total > MAX_TOTAL:
        raise ValueError(f"assets exceed {MAX_TOTAL} bytes in total")


def _function(package, name, parameters, body):
    stable_id = f"{package}.{name}"
    if len(stable_id) > MAX_STABLE_ID:
        raise ValueError(f"stable ID exceeds {MAX_STABLE_ID} bytes: {stable_id}")
    return f'@id("{stable_id}")\nfn {name}({parameters}) -> i64\n{{\n    {body}\n}}\n'


def _asset(package, name, data):
    size = len(data)
    prefix = f"asset_{name}"
    words = [
        str(
            int.from_bytes(
                data[at : at + WORD_BYTES].ljust(WORD_BYTES, b"\0"),
                "little",
                signed=True,
            )
        )
        for at in range(0, size, WORD_BYTES)
    ]
    # Subjects omit comments. Bind the length to a digest-named local so both
    # are part of canonical source without changing the stable accessor ID.
    binding = f"sha256_{hashlib.sha256(data).hexdigest()}"
    length = f"let {binding} = {size};\n    {binding}"
    functions = [_function(package, f"{prefix}_len", "", length)]

    body = "-1"
    if words:
        arms = ", ".join(f"{i} => {word}" for i, word in enumerate(words))
        body = (
            f"if index < 0 || index >= {size} {{ -1 }} else {{ "
            f"let word = index / {WORD_BYTES}; "
            f"let bits = match word {{ {arms}, _ => 0, }}; "
            f"i64_bit_and(i64_ushr(bits, index % {WORD_BYTES} * 8), 255) }}"
        )
    functions.append(_function(package, f"{prefix}_byte", "index: i64", body))

    checks = [
        f"{prefix}_len() == {size}",
        f"{prefix}_byte(-1) == -1",
        f"{prefix}_byte({size}) == -1",
    ]
    if data:
        checks.append(f"{prefix}_byte(0) == {data[0]}")
        checks.append(f"{prefix}_byte({size - 1}) == {data[-1]}")
    test = f"if {' && '.join(checks)} {{ 0 }} else {{ 1 }}"
    functions.append(_function(package, f"test_{prefix}", "", test))
    return functions


def render_assets(package: str, assets: dict[str, bytes]) -> bytes:
    """Return source whose bytes depend only on the package name and assets.

    Raises ValueError for input outside the package-assets v1 limits. Every
    interpolated value is a checked name, an integer or a hexadecimal digest.
    """
    _check(package, assets)
    parts = [f"module {package};\n"]
    for name in sorted(assets):
        parts.extend(_asset(package, name, assets[name]))
    parts.append(_function(package, "main", "", "0"))
    return "\n".join(parts).encode("ascii")
