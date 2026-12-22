"""Reconcile the direct call in the private entry with the checked graph."""

import json
from pathlib import Path

import decoder as d
import replay


def graph_arguments(graph):
    entries = [n for n in graph["nodes"] if n.get("id") == "app.main"]
    d.need(len(entries) == 1, "private entry identity")
    fn = entries[0]
    d.need(
        fn["kind"] == "function"
        and fn["persistent"] is True
        and fn["return_type_id"] == "i64"
        and fn["calls"] == ["app.select"]
        and all(
            fn[k] == []
            for k in ("effects", "params", "requires_graph", "ensures_graph")
        ),
        "private entry signature",
    )
    block = fn["body"]
    d.need(block["kind"] == "block" and block["statements"] == [], "private block")
    call = block["tail"]
    d.need(
        call["kind"] == "call"
        and call["callee"] == "app.select"
        and len(call["args"]) == 2,
        "private call",
    )
    ids = set()
    for expr in (block, call, *call["args"]):
        key = expr["id"]
        d.need(
            isinstance(key, str)
            and key
            and key not in ids
            and expr["type_id"] == "i64"
            and expr["ownership_mode"] == "value",
            "private expression",
        )
        ids.add(key)
    values = []
    for arg in call["args"]:
        d.need(
            arg["kind"] == "int" and arg["value"] in {str(n) for n in range(64)},
            "private literal",
        )
        values.append(int(arg["value"]))
    return values


def decode(raw):
    d.module(raw)
    reader = d.Reader(raw)
    reader.take(8)
    for _ in range(5):
        reader.byte()
        reader.take(reader.uleb())
    d.need(reader.byte() == 10, "code section")
    reader.uleb()
    d.need(reader.uleb() == 3, "code count")
    reader.take(reader.uleb())
    size = reader.uleb()
    pos = reader.pos
    main = reader.take(size)
    d.need(len(main) == 42, "private entry size")
    x, y = main[25], main[27]
    d.need(x < 64 and y < 64, "private immediate")
    d.need(
        main
        == d.PRE
        + bytes([0x42, x, 0x42, y, 0x10, 7])
        + bytes.fromhex("21 00 23 00 41 01 6b 24 00 20 00 0b"),
        "private entry profile",
    )
    return pos, [x, y]


def bind(raw, arguments):
    pos, actual = decode(raw)
    d.need(actual == arguments, "private argument drift")
    return pos


def expose(raw):
    # Modify only section 7 of a test copy. Export function 8 and global 0.
    original = d.string(d.EXPORT) + b"\x00\x09"
    old = b"\x01" + original
    new = (
        b"\x03"
        + original
        + d.string(b"main")
        + b"\x00\x08"
        + d.string(b"depth")
        + b"\x03\x00"
    )

    def section(payload):
        return b"\x07" + d.uleb_encode(len(payload)) + payload

    d.need(raw.count(section(old)) == 1, "ambiguous entry instrumentation")
    return raw.replace(section(old), section(new), 1)


STARTS = (
    0,
    1,
    254,
    255,
    256,
    257,
    0x7FFFFFFF,
    0x80000000,
    0xFFFFFFFD,
    0xFFFFFFFE,
    0xFFFFFFFF,
)


def expected_rows(value, caller_code):
    rows = []
    for before in STARTS:
        for mode in ("throw", "return"):
            after = before
            events = []
            outcome = "returned"
            if 255 <= before < 0xFFFFFFFF:
                # The helper is reached at 255. Higher starting depths
                # fail in the caller, except where i32 wraps to zero.
                after = 257 if before == 255 else before + 1
                events = [[18 if before == 255 else caller_code, after]]
                outcome = "host_exception" if mode == "throw" else "wasm_trap"
            rows.append(
                dict(
                    before=before,
                    mode=mode,
                    events=events,
                    after=after,
                    outcome=outcome,
                    answer=None if events else value,
                )
            )
    return rows


def validate_observations(observed):
    d.need(
        type(observed) is dict and set(observed) == {"entry", "mutant", "status"},
        "private observation count",
    )
    results = {}
    for name, rows in observed.items():
        d.need(
            type(rows) is list and rows and type(rows[0]) is dict,
            "private observations",
        )
        value = rows[0].get("answer")
        d.need(
            type(value) is str and value in {str(n) for n in range(64)},
            "private observation range",
        )
        expected = expected_rows(value, 19 if name == "status" else 18)
        # Compare JSON types too. Python compares True equal to 1.
        d.need(
            json.dumps(rows, sort_keys=True) == json.dumps(expected, sort_keys=True),
            "private guard observation drift",
        )
        results[name] = value
    d.need(
        results.pop("status") == results["entry"],
        "unexpected status-only result change",
    )
    return results


def observe(args, directory, raw, row):
    graph = replay.read(directory / "graph.json", 8 << 20)
    d.need(replay.sha(graph) == row["graph_sha256"], "entry graph drift")
    arguments = graph_arguments(replay.strict_json(graph))
    pos = bind(raw, arguments)
    i = pos + 25
    changed = raw[:i] + bytes([raw[i] ^ 8]) + raw[i + 1 :]
    _, mutated = decode(changed)
    try:
        bind(changed, arguments)
    except ValueError:
        pass
    else:
        raise ValueError("private call mutation escaped graph check")
    status = raw[: pos + 19] + bytes([19]) + raw[pos + 20 :]
    d.need(raw[pos + 19] == 18, "expected caller status")
    try:
        bind(status, arguments)
    except ValueError:
        pass
    else:
        raise ValueError("private status mutation escaped graph check")
    probes = {"entry": expose(raw), "mutant": expose(changed), "status": expose(status)}
    for name, blob in probes.items():
        (directory / (name + ".wasm")).write_bytes(blob)
    script = "observe_entry.mjs"
    (directory / script).write_bytes(
        replay.read(Path(__file__).with_name(script), 65536)
    )
    observations = replay.strict_json(replay.command(directory, args.node, script))
    results = validate_observations(observations)
    d.need(
        args.source or results["entry"] != results["mutant"],
        "ineffective entry mutation",
    )
    row["private_entry"] = {
        "arguments": arguments,
        "mutated_arguments": mutated,
        "mutated_module_sha256": replay.sha(changed),
        "instrumented_sha256": {k: replay.sha(v) for k, v in probes.items()},
        "results": results,
        "restored_depths": [n for n in STARTS if n < 255 or n == 0xFFFFFFFF],
        "guarded_depths": [n for n in STARTS if 255 <= n < 0xFFFFFFFF],
        "observations": observations,
        "status_mutant_sha256": replay.sha(status),
    }
    return changed
