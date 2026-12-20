"""Independently recompute semantic service work and refresh receipt bytes."""

import hashlib

from .common import canonical, is_hex64, require

PROTOCOL = "semaprax.semantic-workspace-service-transport.v1"
RESULT = "semaprax.semantic-workspace-service-transport-result.v1"
PREFIX = "semaprax.semantic-workspace-service"
LIMIT = 65536


def digest(value, kind):
    require(kind in ("work", "refresh"), "unknown_receipt_kind")
    try:
        wire = canonical(value)
    except (TypeError, ValueError, UnicodeError, RecursionError) as error:
        require(False, "invalid_receipt_json", str(error))
    require(len(wire) <= LIMIT, "receipt_limit")
    domain = f"{PREFIX}.{kind}.digest.v1\0".encode("ascii")
    return "sha256:" + hashlib.sha256(domain + len(wire).to_bytes(8, "little") + wire).hexdigest()


def valid_digest(value):
    return (
        isinstance(value, str)
        and len(value) == 71
        and value.startswith("sha256:")
        and is_hex64(value[7:])
    )


def verify_receipt(result, *, base=None):
    require(
        type(result) is dict
        and set(result)
        == {
            "schema",
            "protocol",
            "authority",
            "workspace_revision",
            "project_revision",
            "image_digest",
            "payload",
        },
        "receipt_envelope",
    )
    require(
        result["schema"] == RESULT and result["protocol"] == PROTOCOL and result["authority"] is False,
        "receipt_authority",
    )
    payload = result["payload"]
    kind = "work" if base is None else "refresh"
    keys = {"receipt_digest", "value"}
    if base is not None:
        require(valid_digest(base), "invalid_base")
        keys |= {"old_workspace_revision", "generation_reused"}
    require(type(payload) is dict and set(payload) == keys, "receipt_payload")
    value = payload["value"]
    require(
        type(value) is dict
        and value.get("schema") == f"{PREFIX}-{kind}.v1"
        and value.get("authority") is False,
        "receipt_value",
    )
    for key in ("workspace_revision", "project_revision", "image_digest"):
        require(valid_digest(result[key]) and result[key] == value.get(key), "receipt_identity", key)
    if base is not None:
        require(
            payload["old_workspace_revision"] == value.get("old_workspace_revision") == base,
            "receipt_base",
        )
        require(
            type(payload["generation_reused"]) is bool
            and payload["generation_reused"] is value.get("generation_arc_reused"),
            "receipt_reuse",
        )
        require(
            payload["generation_reused"] is (base == result["workspace_revision"]), "receipt_transition"
        )
        if payload["generation_reused"]:
            require(
                value.get("old_project_revision") == result["project_revision"]
                and value.get("old_image_digest") == result["image_digest"],
                "receipt_reused_identity",
            )
        require(
            valid_digest(value.get("old_project_revision"))
            and valid_digest(value.get("old_image_digest")),
            "receipt_old_identity",
        )
    require(
        valid_digest(payload["receipt_digest"]) and payload["receipt_digest"] == digest(value, kind),
        "receipt_digest",
    )
    return True
