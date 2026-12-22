"""Read-only comparison of declared import contracts in verified standalone modules."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "graph_review"))
import review  # noqa: E402

PROFILE = "semaprax.adapter-profile.v1"
SCHEMAS = {"semaprax.graph.v10", "semaprax.graph.v25"}
PRELUDE = {
    "variant": {"core.option", "core.result"},
    "variant_case": {
        "core.option.none",
        "core.option.some",
        "core.result.ok",
        "core.result.err",
    },
    "case_field": {
        "core.option.some.value",
        "core.result.ok.value",
        "core.result.err.error",
    },
}
LIMIT = review.MAX_REPORT
TOKENS = ("effects", "required_authority", "interface_permits")
TARGET = ("owner", "import_key", "native_rust")
OWNERSHIP = {"own", "value", "borrow", "shared"}


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def decode(raw):
    def unique(pairs):
        result = dict(pairs)
        require(len(result) == len(pairs), "duplicate key")
        return result

    def reject(_):
        raise ValueError("invalid number")

    return json.loads(
        raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=reject
    )


def shape(row, keys):
    require(type(row) is dict and set(row) == set(keys.split()), "invalid fields")


def name(value):
    require(
        type(value) is str
        and value
        and len(value.encode()) <= 4096
        and value.isprintable(),
        "invalid name",
    )
    return value


def names(items):
    require(type(items) is list, "expected token list")
    result = sorted(name(t) for t in items)
    require(len(set(result)) == len(result), "duplicate token")
    return result


def sha(value):
    require(
        type(value) is str and re.fullmatch(r"sha256:[0-9a-f]{64}", value),
        "invalid digest",
    )


def digest(value):
    return review.digest(review.encode(value))


def contract(value):
    shape(value, "interface name parameters result failure drops")
    name(value["interface"])
    name(value["name"])
    params = value["parameters"]
    require(type(params) is list, "invalid parameters")
    for p in params:
        shape(p, "name type_id ownership_mode consumes_on_failure")
        name(p["name"])
        name(p["type_id"])
        require(
            p["ownership_mode"] in OWNERSHIP and type(p["consumes_on_failure"]) is bool,
            "invalid ownership",
        )
    result = value["result"]
    shape(
        result,
        "type ownership_mode producer out_slot_initialization ownership_transfer",
    )
    name(result["type"])
    require(
        result["ownership_mode"] in OWNERSHIP
        and result["producer"] == "callee"
        and result["out_slot_initialization"] == "success_only"
        and result["ownership_transfer"] == "final_zero_status_commit",
        "invalid result contract",
    )
    failure = value["failure"]
    if failure != {"kind": "infallible"}:
        shape(failure, "kind domain_id normalization")
        name(failure["domain_id"])
        require(
            failure["kind"] == "status"
            and failure["normalization"] == "semaprax.status.v1",
            "invalid failure",
        )
    require(type(value["drops"]) is dict, "invalid finalizers")
    for key, owner in value["drops"].items():
        name(key)
        name(owner)


def signature(key, row):
    return digest([PROFILE, key, {k: v for k, v in row.items() if k != "digest"}])


def validate(profile):
    shape(profile, "schema authority module evidence bindings")
    require(
        profile["schema"] == PROFILE and profile["authority"] == "none",
        "invalid profile",
    )
    name(profile["module"])
    evidence = profile["evidence"]
    shape(evidence, "source graph revision compiler driver reader schema")
    require(evidence["schema"] in SCHEMAS, "unsupported graph")
    for field in ("source", "graph", "revision", "compiler", "driver", "reader"):
        sha(evidence[field])
    rows = profile["bindings"]
    require(
        type(rows) is dict and len(rows) <= review.MAX_FUNCTIONS, "invalid bindings"
    )
    for key, row in rows.items():
        name(key)
        shape(
            row,
            "owner import_key native_rust contract effects required_authority interface_permits digest",
        )
        name(row["owner"])
        name(row["import_key"])
        require(type(row["native_rust"]) is bool, "invalid native binding")
        require(
            not row["native_rust"] or evidence["schema"] == "semaprax.graph.v25",
            "unexpected native binding",
        )
        for field in TOKENS:
            require(names(row[field]) == row[field], "noncanonical tokens")
        contract(row["contract"])
        require(row["digest"] == signature(key, row), "binding digest mismatch")


def declarations(graph):
    nodes = graph["nodes"]
    require(type(nodes) is list and len(nodes) <= review.MAX_FUNCTIONS, "invalid nodes")
    by_id, interfaces, imports, drops = {}, {}, {}, {}
    common = "id kind identity_origin persistent"
    native = graph["schema"] == "semaprax.graph.v25"
    for node in nodes:
        require(type(node) is dict, "invalid node")
        key = name(node["id"])
        require(key not in by_id, "duplicate declaration")
        by_id[key] = node
        kind = node["kind"]
        if kind == "function":
            continue
        # Both module schemas include the compiler's Option and Result
        # prelude even when the source has no user-defined aggregates.
        if kind in ("variant", "variant_case", "case_field"):
            require(
                node["persistent"] is True
                and node["identity_origin"] == "compiler_owned"
                and key in PRELUDE[kind],
                "unexamined aggregate",
            )
            continue
        require(
            node["persistent"] is True and node["identity_origin"] == "explicit",
            "persistent declaration required",
        )
        if kind == "interface":
            shape(node, common + " name permits imports")
            name(node["name"])
            names(node["permits"])
            interfaces[key] = set(names(node["imports"]))
        elif kind == "import":
            shape(
                node,
                common
                + " name owner import_key parameters result failure effects required_authority"
                + (" native_rust" if native else ""),
            )
            require(node["import_key"] == key, "inconsistent import key")
            imports[key] = node
        elif kind == "resource":
            shape(node, common + " name memory type_id drop")
            name(node["drop"])
        elif kind == "resource_drop":
            if node["strategy"] == "imported":
                shape(node, common + " owner strategy import import_key")
                require(
                    node["import"] == node["import_key"], "inconsistent finalizer key"
                )
                drops.setdefault(node["import"], {})[key] = node["owner"]
            else:
                shape(node, common + " owner strategy")
                require(node["strategy"] == "trivial", "unknown finalizer")
        else:
            raise ValueError("unexamined declaration")
    for key, node in by_id.items():
        if node["kind"] == "resource":
            drop = by_id[node["drop"]]
            require(
                drop["kind"] == "resource_drop" and drop["owner"] == key,
                "invalid resource drop",
            )
        elif node["kind"] == "resource_drop":
            owner = by_id[node["owner"]]
            require(
                owner["kind"] == "resource" and owner["drop"] == key,
                "invalid resource owner",
            )
    require(drops.keys() <= imports.keys(), "unknown finalizer")
    for owner, members in interfaces.items():
        require(
            all(k in imports and imports[k]["owner"] == owner for k in members),
            "invalid interface",
        )
    require(
        native == any(n.get("native_rust") is True for n in imports.values()),
        "inconsistent native schema",
    )
    # A large interface can fan out to many bindings. Bound repeated
    # permit data while building the projection, before serialization.
    remaining = LIMIT
    rows = {}
    for key, node in imports.items():
        owner = node["owner"]
        require(owner in interfaces and key in interfaces[owner], "unowned binding")
        interface = by_id[owner]
        row = dict(
            owner=owner,
            import_key=node["import_key"],
            native_rust=node.get("native_rust", False),
            interface_permits=names(interface["permits"]),
            effects=names(node["effects"]),
            required_authority=names(node["required_authority"]),
            contract=dict(
                interface=interface["name"],
                name=node["name"],
                parameters=node["parameters"],
                result=node["result"],
                failure=node["failure"],
                drops=drops.get(key, {}),
            ),
        )
        row["digest"] = signature(key, row)
        remaining -= len(review.encode(row))
        require(remaining >= 0, "candidate exceeds limit")
        rows[key] = row
    return rows


def candidate(data, source, pins):
    require(len(data) <= review.MAX_GRAPH, "graph exceeds limit")
    graph = decode(data)
    require(
        type(graph) is dict
        and graph["schema"] in SCHEMAS
        and graph["view"] == {"kind": "module"},
        "unsupported graph",
    )
    result = dict(
        schema=PROFILE,
        authority="none",
        module=graph["module"],
        evidence=dict(
            **pins,
            source=review.digest(source),
            graph=review.digest(data),
            revision=graph["revision"],
            schema=graph["schema"],
        ),
        bindings=declarations(graph),
    )
    validate(result)
    require(len(review.encode(result)) <= LIMIT, "candidate exceeds limit")
    return result


def compare(current, raw, compact):
    baseline = decode(raw)
    validate(baseline)
    old, new = baseline["bindings"], current["bindings"]
    changes = {}
    for key in sorted(old.keys() | new.keys()):
        before, after = old.get(key, {}), new.get(key, {})
        if before == after:
            continue
        change = {}
        if not before or not after:
            change["binding"] = "missing" if after else "surplus"
        else:
            targets = [k for k in TARGET if before[k] != after[k]]
            if targets:
                change["retargeted"] = targets
            drift = sorted(
                k
                for k in before["contract"]
                if before["contract"][k] != after["contract"][k]
            )
            if drift:
                change["contract"] = drift
        for field in TOKENS:
            prior, live = set(before.get(field, [])), set(after.get(field, []))
            if prior != live:
                change[field] = dict(
                    excess=sorted(live - prior), shortfall=sorted(prior - live)
                )
        if not compact:
            change.update(baseline=before or None, current=after or None)
        changes[key] = change
    module_changed = current["module"] != baseline["module"]
    return dict(
        schema="semaprax.adapter-review.v1",
        authority="none",
        baseline=review.digest(raw),
        candidate=digest(current),
        compact=compact,
        module_changed=module_changed,
        match=not (changes or module_changed),
        changes=changes,
    )


def tools(compiler):
    return {
        k: review._file_digest(p)
        for k, p in (
            ("compiler", compiler),
            ("driver", Path(__file__).resolve()),
            ("reader", Path(review.__file__).resolve()),
        )
    }


def run(args):
    require(0 < args.max_bytes <= LIMIT, "invalid byte budget")
    require(not args.compact or args.baseline is not None, "compact requires baseline")
    require(
        args.compiler.is_absolute() and args.compiler.is_file(),
        "absolute compiler required",
    )
    require(
        args.scratch.is_absolute() and args.scratch.is_dir(),
        "absolute scratch required",
    )
    source = review.read(args.source, review.MAX_SOURCE)
    baseline = review.read(args.baseline, LIMIT) if args.baseline else None
    prior = review.read(args.verify, LIMIT) if args.verify else None
    pins = tools(args.compiler)
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(args.scratch)
        data, binary = review.compile_snapshot(args.compiler, source, pins["compiler"])
        current = candidate(data, source, pins)
        result = (
            current if baseline is None else compare(current, baseline, args.compact)
        )
        wire = review.encode(result)
        require(len(wire) <= args.max_bytes, "response exceeds limit")
        require(prior is None or wire == prior, "stale receipt")
        require(
            review.compile_snapshot(args.compiler, source, binary) == (data, binary),
            "graph drift",
        )
    finally:
        tempfile.tempdir = previous
    require(
        tools(args.compiler) == pins
        and source == review.read(args.source, review.MAX_SOURCE)
        and (baseline is None or baseline == review.read(args.baseline, LIMIT))
        and (prior is None or prior == review.read(args.verify, LIMIT)),
        "input drift",
    )
    return wire, 0 if result.get("match", True) else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for field in ("compiler", "source", "scratch", "baseline", "verify"):
        parser.add_argument(
            "--" + field, type=Path, required=field in ("compiler", "source", "scratch")
        )
    parser.add_argument("--max-bytes", type=int, default=LIMIT)
    parser.add_argument("--compact", action="store_true")
    try:
        wire, code = run(parser.parse_args())
        sys.stdout.buffer.write(wire)
        return code
    except (
        ValueError,
        TypeError,
        KeyError,
        OSError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"adapter review refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
