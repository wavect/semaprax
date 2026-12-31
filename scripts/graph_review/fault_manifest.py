"""Bounded local contract-fault trial manifests and graph admission."""

import re

import review
from regression import require

MAX_MANIFEST = 256 * 1024
MAX_FRAGMENT = 8 * 1024
MAX_FAULTS = 32
NAME = re.compile(r"[a-z][a-z0-9_]{0,63}\Z")
TARGET = re.compile(r"[A-Za-z_][A-Za-z0-9_.:-]{0,511}\Z")


def _item(item):
    require(
        type(item) is dict
        and set(item)
        in (
            {"name", "target", "before", "after"},
            {"name", "target", "before", "after", "equivalent"},
        ),
        "invalid fault item",
    )
    require(
        type(item["name"]) is str and NAME.fullmatch(item["name"]) is not None,
        "invalid fault name",
    )
    require(
        type(item["target"]) is str and TARGET.fullmatch(item["target"]) is not None,
        "invalid fault target",
    )
    for key in ("before", "after"):
        value = item[key]
        require(type(value) is str, "invalid fault fragment")
        try:
            encoded = value.encode("utf-8")
        except UnicodeError as error:
            raise ValueError("invalid fault fragment") from error
        require(
            len(encoded) <= MAX_FRAGMENT and (key != "before" or encoded),
            "invalid fault fragment",
        )
    require(item["before"] != item["after"], "unchanged fault fragment")
    if "equivalent" in item:
        reason = item["equivalent"]
        require(
            type(reason) is str and bool(reason.strip()), "invalid equivalent reason"
        )
        try:
            require(
                len(reason.encode("utf-8")) <= MAX_FRAGMENT,
                "equivalent reason too large",
            )
        except UnicodeError as error:
            raise ValueError("invalid equivalent reason") from error


def parse(data: bytes) -> list[dict]:
    require(
        type(data) is bytes and 0 < len(data) <= MAX_MANIFEST, "invalid fault manifest"
    )
    try:
        document = review.decode(data, MAX_MANIFEST)
    except (UnicodeError, RecursionError) as error:
        raise ValueError("invalid fault manifest") from error
    require(
        type(document) is dict
        and set(document) == {"schema", "faults"}
        and document["schema"] == "semaprax.contract-faults.v1"
        and type(document["faults"]) is list
        and 1 <= len(document["faults"]) <= MAX_FAULTS,
        "invalid fault manifest",
    )
    names = set()
    for item in document["faults"]:
        _item(item)
        require(item["name"] not in names, "duplicate fault name")
        names.add(item["name"])
    return document["faults"]


def edit(source: bytes, item: dict) -> bytes:
    require(
        type(source) is bytes and 0 < len(source) <= review.MAX_SOURCE,
        "invalid fault source",
    )
    _item(item)
    before, after = item["before"].encode("utf-8"), item["after"].encode("utf-8")
    # Count overlapping occurrences too, so no ambiguous match is accepted.
    start = source.find(before)
    require(
        start >= 0 and source.find(before, start + 1) < 0, "fault match is not unique"
    )
    result = source[:start] + after + source[start + len(before) :]
    require(len(result) <= review.MAX_SOURCE, "fault source too large")
    return result


def validate(before: dict, after: dict, target: str) -> None:
    require(
        type(target) is str and TARGET.fullmatch(target) is not None,
        "invalid fault target",
    )

    def graph(value):
        require(
            type(value) is dict
            and type(value.get("revision")) is str
            and bool(value["revision"])
            and type(value.get("schema")) is str
            and type(value.get("nodes")) is list,
            "invalid checked graph",
        )
        nodes = {}
        for node in value["nodes"]:
            require(
                type(node) is dict
                and type(node.get("id")) is str
                and node["id"]
                and node["id"] not in nodes,
                "invalid graph node identity",
            )
            nodes[node["id"]] = node
        return nodes, {
            key: val for key, val in value.items() if key not in ("revision", "nodes")
        }

    old, old_other = graph(before)
    new, new_other = graph(after)
    require(
        review.encode(old_other) == review.encode(new_other)
        and old.keys() == new.keys(),
        "fault changed graph inventory",
    )
    require(target in old, "fault target missing")
    for key in old:
        if key != target:
            require(
                review.encode(old[key]) == review.encode(new[key]),
                "fault changed another node",
            )
    left, right = old[target], new[target]
    for node in (left, right):
        require(
            node.get("kind") == "function"
            and node.get("persistent") is True
            and node.get("identity_origin") == "explicit"
            and type(node.get("body")) is dict,
            "invalid fault target function",
        )
        # Checked arithmetic adds its own failure edges. Only admit
        # compiler-generated scalar plans that own and finalize nothing.
        # Both plans remain intact in their respective graph digests.
        plan = node.get("cleanup")
        require(
            type(plan) is dict
            and plan.get("schema") == "semaprax.cleanup-plan.v2"
            and plan.get("kind") == "cleanup_plan"
            and plan.get("slots") == []
            and plan.get("entry_state", {}).get("live_owned_parameters") == []
            and all(r["slots"] == [] for r in plan["regions"])
            and all(e["finalize_in_order"] == [] for e in plan["exits"])
            and not node["effects"]
            and node["return_type_id"] in ("bool", "i64")
            and all(
                p["type_id"] in ("bool", "i64") and p["ownership_mode"] == "value"
                for p in node["params"]
            ),
            "expected pure scalar target without owned cleanup",
        )

    def header(node):
        return review.encode(
            {k: v for k, v in node.items() if k not in ("body", "cleanup")}
        )

    require(header(left) == header(right), "fault changed target interface")
    require(
        review.encode(left["body"]) != review.encode(right["body"]),
        "fault did not change body",
    )
