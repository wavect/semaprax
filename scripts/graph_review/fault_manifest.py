"""Bounded local contract-fault trial manifests and graph admission."""

import re
from pathlib import Path
import tempfile

import regression

import review
import contract_exercise
import call_inventory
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
            {"name", "target", "body"},
            {"name", "target", "body", "equivalent"},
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
    for key in ("body",) if "body" in item else ("before", "after"):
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
    if "body" in item:
        require(
            item["body"].startswith("{") and item["body"].endswith("}"),
            "expected braced body",
        )
    else:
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


def parse(data: bytes) -> dict:
    require(
        type(data) is bytes and 0 < len(data) <= MAX_MANIFEST, "invalid fault manifest"
    )
    try:
        document = review.decode(data, MAX_MANIFEST)
    except (UnicodeError, RecursionError) as error:
        raise ValueError("invalid fault manifest") from error
    require(
        type(document) is dict
        and set(document) in ({"schema", "faults"}, {"schema", "source", "faults"})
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
    if "source" in document:
        require(
            type(document["source"]) is str
            and re.fullmatch("sha256:[a-f0-9]{64}", document["source"]),
            "bad source binding",
        )
    else:
        require(
            all("body" not in item for item in document["faults"]),
            "body selector requires source binding",
        )
    return document


def spans(compiler, source, graph, document):
    digest = review.digest(source)
    require(document.get("source", digest) == digest, "stale fault selector")
    if not any("body" in row for row in document["faults"]):
        return {}
    # Reacquire offsets from the compiler on private bytes, never the manifest.
    with tempfile.TemporaryDirectory(prefix="fault-targets-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(source)
        code, raw = regression.run(
            work, [compiler, "verify", "--fault-targets", "probe.spx"]
        )
        require(
            code == 0 and probe.read_bytes() == source, "compiler refused fault targets"
        )
    report = review.decode(raw)
    require(
        report["schema"] == "semaprax.fault-targets.v1"
        and report["authority"] == "none"
        and report["source"] == digest
        and report["revision"] == graph["revision"],
        "wrong target snapshot",
    )
    result = {}
    for row in report["targets"]:
        key, start, end = row["id"], row["start"], row["end"]
        require(
            key not in result
            and type(start) is int
            and type(end) is int
            and 0 <= start < end <= len(source)
            and source[start : start + 1] == b"{"
            and source[end - 1 : end] == b"}",
            "invalid target span",
        )
        result[key] = (start, end)
    return result


def edit(source: bytes, item: dict, locations: dict) -> bytes:
    require(
        type(source) is bytes and 0 < len(source) <= review.MAX_SOURCE,
        "invalid fault source",
    )
    _item(item)
    if "body" in item:
        require(item["target"] in locations, "unknown body selector")
        start, end = locations[item["target"]]
        after = item["body"].encode()
    else:
        before, after = item["before"].encode("utf-8"), item["after"].encode("utf-8")
        # Count overlapping occurrences too, so no ambiguous match is accepted.
        start = source.find(before)
        require(
            start >= 0 and source.find(before, start + 1) < 0,
            "fault match is not unique",
        )
        end = start + len(before)
    result = source[:start] + after + source[end:]
    require(len(result) <= review.MAX_SOURCE, "fault source too large")
    return result


def validate(before: dict, after: dict, target: str) -> list[str]:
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
    require(old.keys() == new.keys() and target in old, "fault changed graph inventory")
    left, right = old[target], new[target]
    require(
        left["kind"] in ("function", "function_template")
        and left["persistent"] is True
        and left["identity_origin"] == "explicit",
        "invalid fault target function",
    )
    generic = left["kind"] == "function_template"
    affected = {
        key
        for key, node in old.items()
        if node["kind"] == "function_instance" and node["template"] == target
    }
    require(generic == bool(affected), "uninstantiated template")
    for key in old:
        if key != target and key not in affected:
            require(
                review.encode(old[key]) == review.encode(new[key]),
                "fault changed another node",
            )
            continue
        ignored = {"body"} if generic and key == target else {"body", "cleanup"}

        def header(node):
            return review.encode({k: v for k, v in node.items() if k not in ignored})

        require(header(old[key]) == header(new[key]), "fault changed target interface")
        require(
            type(old[key]["body"]) is dict and type(new[key]["body"]) is dict,
            "fault missing checked body",
        )
    require(
        review.encode(left["body"]) != review.encode(right["body"]),
        "fault did not change body",
    )
    for original, nodes, metadata in (
        (before, old, old_other),
        (after, new, new_other),
    ):
        if "generic_instance_ownership" in metadata:
            metadata["generic_instance_ownership"] = ownership_header(
                original, nodes, affected
            )
    require(
        review.encode(old_other) == review.encode(new_other),
        "fault changed graph inventory",
    )
    for doc in (before, after):
        checked = contract_exercise.inventory(doc)
        for key in affected or {target}:
            scalar_plan(checked[key])
    return sorted(affected)


def concrete_id(revision, node):
    # Mirror graph/generic_instances.rs identity() for the admitted scalar types.
    parts = [
        revision,
        node["template"],
        *(call_inventory.scalar(t) for t in node["type_arguments"]),
    ]
    encoded = [p.encode() for p in parts]
    return review.digest(
        b"semaprax.generic-instance-identity.v1\0"
        + b"".join(len(p).to_bytes(8, "little") + p for p in encoded)
    )


def ownership_header(graph, nodes, affected):
    # The compiler regenerates revision links on all instances. Only the
    # selected specializations may change their body and plan digests.
    by_instance = {
        n["instance"]: n for n in nodes.values() if n["kind"] == "function_instance"
    }
    rows = []
    observed = set()
    for row in graph["generic_instance_ownership"]:
        key = row["execution_id"]
        require(
            key in nodes
            and key not in observed
            and nodes[key]["kind"] == "function_instance"
            and row["source_revision"] == graph["revision"]
            and row["concrete_instance"] == concrete_id(graph["revision"], nodes[key])
            and row["program_root_association"]
            == dict(
                kind="enclosing_semantic_program", source_revision=graph["revision"]
            )
            and row["execution_instance"] == nodes[key]["instance"]
            and row["template"] == nodes[key]["template"]
            and row["body_reference"] == key
            and review.encode(row["cleanup_plan"])
            == review.encode(nodes[key]["cleanup"]),
            "invalid instance binding",
        )
        observed.add(key)
        generated = {
            "source_revision",
            "program_root_association",
            "concrete_instance",
            "call_edges",
        }
        if key in affected:
            generated.update(("cleanup_plan", "cleanup_plan_digest"))
        header = {k: v for k, v in row.items() if k not in generated}
        edges = []
        for edge in row["call_edges"]:
            other = by_instance.get(edge["callee_execution_instance"])
            require(
                other is not None
                and edge["caller_instance"] == row["concrete_instance"]
                and edge["callee_instance"] == concrete_id(graph["revision"], other)
                and edge["callee_template"] == other["template"],
                "invalid generic edge binding",
            )
            edges.append(
                {
                    k: v
                    for k, v in edge.items()
                    if k not in ("caller_instance", "callee_instance")
                }
            )
        rows.append(dict(header, call_edges=edges))
    require(
        observed
        == {key for key, n in nodes.items() if n["kind"] == "function_instance"},
        "missing instance binding",
    )
    return rows


def scalar_plan(node):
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
