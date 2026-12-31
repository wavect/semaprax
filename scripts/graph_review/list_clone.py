"""Recognize the checked, compiler-projected i64 vector-copy helper.

This is an exact graph-shape allowlist, not a proof of arbitrary loops.  The
caller must authenticate the compiler graph and builtin identities separately.
"""

import hashlib
import json

# Complete node, including signature, body, calls, ownership and cleanup plan,
# from the checked vec_copied_i64 helper. Only its declaration ID is normalized.
_COPY_SHA256 = "56fa3ea2b3b101b6c6681aa38320e4e8a0f2d42aea0f3cdd9676bd62071a0b3a"


def inspect_clone(node):
    """Return whether node is precisely the admitted vector-copy helper."""
    if type(node) is not dict:
        return False
    identity = node.get("id")
    if (
        type(identity) is not str
        or not identity
        or len(identity.encode("utf-8")) > 1024
        or node.get("kind") != "function"
        or node.get("name") != "vec_copied_i64"
        or node.get("identity_origin") != "explicit"
        or node.get("persistent") is not True
    ):
        return False
    prefix = f"declaration:{len(identity.encode('utf-8'))}:{identity}:"

    def normalize(value, depth=0):
        if depth > 128:
            raise ValueError("graph nesting")
        if type(value) is str:
            # Keep normalization injective even on hostile graph strings.
            if value == "@function" or value.startswith("@declaration:"):
                raise ValueError("reserved normalization marker")
            if value == identity:
                return "@function"
            if value.startswith(prefix):
                return "@declaration:" + value[len(prefix) :]
            return value
        if type(value) is list:
            return [normalize(item, depth + 1) for item in value]
        if type(value) is dict:
            if any(type(key) is not str for key in value):
                raise ValueError("invalid graph key")
            return {key: normalize(item, depth + 1) for key, item in value.items()}
        if value is None or type(value) in (bool, int):
            return value
        raise ValueError("invalid graph value")

    try:
        data = json.dumps(
            normalize(node), sort_keys=True, separators=(",", ":"), ensure_ascii=True
        ).encode("ascii")
        return len(data) <= 65536 and hashlib.sha256(data).hexdigest() == _COPY_SHA256
    except (ValueError, RecursionError, UnicodeError, OverflowError):
        return False
