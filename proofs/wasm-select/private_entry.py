"""Reconcile the direct call in the private entry with the checked graph."""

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
    probes = {"entry": expose(raw), "mutant": expose(changed)}
    for name, blob in probes.items():
        (directory / (name + ".wasm")).write_bytes(blob)
    script = "observe_entry.mjs"
    (directory / script).write_bytes(
        replay.read(Path(__file__).with_name(script), 65536)
    )
    results = replay.strict_json(replay.command(directory, args.node, script))
    d.need(set(results) == set(probes), "private observation count")
    for value in results.values():
        d.need(
            str(int(value)) == value and 0 <= int(value) < 64,
            "private observation range",
        )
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
        "restored_depths": [0, 254],
        "guarded_depths": [255, 256],
    }
    return changed
