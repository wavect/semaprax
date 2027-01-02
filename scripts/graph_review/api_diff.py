"""Read-only checked interface observations and scoped caller witnesses."""

import argparse
import hashlib
import subprocess
import sys
from pathlib import Path

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import impact  # noqa: E402
import review  # noqa: E402


def signature(node):
    if (
        type(node) is not dict
        or node.get("kind") != "function"
        or node.get("persistent") is not True
    ):
        raise ValueError("expected persistent function")
    name, params = node.get("name"), node.get("params")
    result, return_type = node.get("result"), node.get("return_type_id")
    if (
        type(name) is not str
        or not name
        or type(params) is not list
        or len(params) > 4096
        or type(return_type) is not str
        or not return_type
        or type(result) is not dict
        or result.get("type_id") != return_type
        or type(result.get("ownership_mode")) is not str
        or not result["ownership_mode"]
    ):
        raise ValueError("invalid checked signature")
    result_params = []
    for param in params:
        if type(param) is not dict or any(
            type(param.get(k)) is not str or not param[k]
            for k in ("name", "type_id", "ownership_mode")
        ):
            raise ValueError("invalid checked parameter")
        result_params.append(
            {key: param[key] for key in ("name", "type_id", "ownership_mode")}
        )
    return {
        "name": name,
        "params": result_params,
        "return_type_id": return_type,
        "return_ownership_mode": result["ownership_mode"],
    }


def clause_digests(node, phase):
    if node is None:
        return []
    values = node.get(phase + "_graph")
    if type(values) is not list or len(values) > 32768:
        raise ValueError("invalid checked clauses")
    # Checked trees include revision-scoped IDs; these are representation
    # differences and never logical implication or contract equivalence.
    return [review.digest(review.encode(value)) for value in values]


def clauses(old, new, phase):
    before, after = clause_digests(old, phase), clause_digests(new, phase)
    changed = []
    for index in range(max(len(before), len(after))):
        left = before[index] if index < len(before) else None
        right = after[index] if index < len(after) else None
        if left != right:
            changed.append(
                {
                    "index": index,
                    "kind": "added"
                    if left is None
                    else "removed"
                    if right is None
                    else "changed",
                    "before": left,
                    "after": right,
                }
            )
    return {
        "before_count": len(before),
        "after_count": len(after),
        "before": before,
        "after": after,
        "changes": changed,
    }


def observe(identity, old, new):
    before_signature = signature(old) if old is not None else None
    after_signature = signature(new) if new is not None else None
    old_effects = review.names(old, "effects") if old is not None else []
    new_effects = review.names(new, "effects") if new is not None else []
    phases = {phase: clauses(old, new, phase) for phase in ("requires", "ensures")}
    kind = "added" if old is None else "removed" if new is None else "changed"
    changed = (
        kind != "changed"
        or before_signature != after_signature
        or old_effects != new_effects
        or any(phases[p]["changes"] for p in phases)
    )
    if not changed:
        return None
    return {
        "id": identity,
        "kind": kind,
        "signature_changed": before_signature != after_signature,
        "before_signature": before_signature,
        "after_signature": after_signature,
        "effects_added": sorted(set(new_effects) - set(old_effects)),
        "effects_removed": sorted(set(old_effects) - set(new_effects)),
        "clauses": phases,
    }


def compare(old_data, old_source, new_data, new_source, binary, ids_data, roots_data):
    ids = impact.roots_from_bytes(ids_data)
    roots = impact.roots_from_bytes(roots_data)
    old, old_nodes, old_other = impact.checked(old_data, old_source, binary)
    new, new_nodes, new_other = impact.checked(new_data, new_source, binary)
    all_ids = old_nodes.keys() | new_nodes.keys()
    if any(key not in all_ids for key in ids + roots):
        raise ValueError("unknown selected interface or root ID")
    rows = []
    remaining = review.MAX_REPORT
    for identity in ids:
        change = observe(identity, old_nodes.get(identity), new_nodes.get(identity))
        if change is not None:
            remaining -= len(review.encode(change))
            if remaining < 0:
                raise ValueError("interface changes exceed output limit")
            rows.append(change)
    seeds = [row["id"] for row in rows]
    before_closure = impact.reverse_closure(old, seeds)
    after_closure = impact.reverse_closure(new, seeds)
    uncertain = old_other != new_other
    consumers = [
        {
            "id": key,
            "before_present": key in old_nodes,
            "after_present": key in new_nodes,
            "selected": uncertain or key in before_closure or key in after_closure,
            "before": before_closure.get(key),
            "after": after_closure.get(key),
        }
        for key in roots
    ]
    report = {
        "schema": "semaprax.checked-api-diff.v1",
        "authority": "none",
        "compiler": binary,
        "interface_inventory_sha256": review.digest(ids_data),
        "root_inventory_sha256": review.digest(roots_data),
        "interface_inventory_empty": not ids,
        "root_inventory_empty": not roots,
        "before": {key: old[key] for key in ("source", "graph", "revision")},
        "after": {key: new[key] for key in ("source", "graph", "revision")},
        "noncall_change": uncertain,
        "changes": rows,
        "before_witnesses": before_closure,
        "after_witnesses": after_closure,
        "roots": consumers,
    }
    wire = review.encode(report)
    if len(wire) > review.MAX_REPORT:
        raise ValueError("API diff exceeds output limit")
    return wire


def generate(compiler, before, after, ids_path, roots_path):
    paths = (before, after, ids_path, roots_path)
    limits = (
        review.MAX_SOURCE,
        review.MAX_SOURCE,
        impact.MAX_INVENTORY,
        impact.MAX_INVENTORY,
    )
    contents = [review.read(path, cap) for path, cap in zip(paths, limits, strict=True)]
    old_graph, binary = review.compile_snapshot(compiler, contents[0])
    new_graph, binary2 = review.compile_snapshot(compiler, contents[1])
    if binary != binary2:
        raise ValueError("compiler changed between snapshots")
    wire = compare(
        old_graph, contents[0], new_graph, contents[1], binary, contents[2], contents[3]
    )
    if any(
        review.read(path, cap) != data
        for path, cap, data in zip(paths, limits, contents, strict=True)
    ):
        raise ValueError("input changed during analysis")
    with compiler.open("rb") as stream:
        actual = "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
    if actual != binary:
        raise ValueError("compiler changed during analysis")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for arg in ("compiler", "before", "after", "ids", "roots"):
        parser.add_argument("--" + arg, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        wire = generate(args.compiler, args.before, args.after, args.ids, args.roots)
        if (
            args.verify is not None
            and review.read(args.verify, review.MAX_REPORT) != wire
        ):
            raise ValueError("receipt differs from fresh checked result")
        sys.stdout.buffer.write(wire)
        return 0
    except (ValueError, OSError, subprocess.TimeoutExpired) as error:
        print(f"api diff refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
