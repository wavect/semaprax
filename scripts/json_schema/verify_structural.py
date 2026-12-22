"""Replay structural decisions, including measured AILANG equality pairs."""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from verify_extended import ROOT, g, drivers, measure_cases, cost  # noqa: E402

RELEASE = ROOT / "benchmarks/cross-language-v1/ailang/equality/local.json"
PIN = "sha256:65f81e2e669cc2122075b74895377ad6f964c8f62af8089b3725e4c9c18be3ff"
OK = ("ok", "")
DUP = ("uniqueItems", "/uniqueItems")
BAD = ("document", "")
LIMIT = ("limit", "")


def pairs():
    raw = RELEASE.read_bytes()
    assert g.digest(raw) == PIN
    doc = json.loads(raw)
    cases = []
    counts = dict(agreed=0, differed=0, unavailable=0, controls=0)
    for row in doc["cases"]:
        expected = row["expected"]
        result = row["runs"]["default"]["equal"]
        assert set(row["runs"]) == {"default", "bytecode", "strict"}
        assert all(mode["equal"] is result for mode in row["runs"].values())
        if expected is None:
            counts["controls"] += 1
            verdict = BAD
        else:
            assert type(expected) is bool
            counts[
                "unavailable"
                if result is None
                else "agreed"
                if result is expected
                else "differed"
            ] += 1
            verdict = DUP if expected else OK
        # The two original lexemes stay intact. A duplicate means equal.
        cases.append(("[" + row["left"] + "," + row["right"] + "]", *verdict))
    assert counts == dict(agreed=20, differed=15, unavailable=1, controls=4)
    return cases, counts


def values():
    schema = rb"""{"type":"object","properties":{
    "a":{"const":{"x":[true,1.0,{"y":"\ud83d\ude00"}],"a/b":null}},
    "b":{"enum":[[],{},false,0,{"$ref":"#","nested":[3e1]},1234567890123456789.0123456789]},
    "c":{"enum":[]},"d":{"const":1e400},
    "bag":{"uniqueItems":true,"prefixItems":[{"type":"integer"}],"items":{"type":"number"}},
    "mix":{"uniqueItems":false}
    }}"""
    return schema, [
        (r'{"a":{"a\/b":null,"\u0078":[true,10e-1,{"y":"\ud83d\ude00"}]}}', *OK),
        ('{"a":{"x":[1,1,{"y":"😀"}],"a/b":null}}', "const", "/properties/a/const"),
        (
            '{"a":{"a/b":null,"x":[true,1,{"y":"😀"}],"z":3}}',
            "const",
            "/properties/a/const",
        ),
        ('{"b":{"nested":[30],"$ref":"#"}}', *OK),
        ('{"b":false}', *OK),
        ('{"b":0.0}', *OK),
        ('{"b":[]}', *OK),
        ('{"b":true}', "enum", "/properties/b/enum"),
        ('{"b":1234567890123456789.01234567890}', *OK),
        ('{"b":1234567890123456789.01234567891}', "enum", "/properties/b/enum"),
        ('{"c":null}', "enum", "/properties/c/enum"),
        ('{"d":10e399}', *OK),
        ('{"bag":[1,1.0]}', "uniqueItems", "/properties/bag/uniqueItems"),
        ('{"bag":[1,true,true]}', "type", "/properties/bag/items/type"),
        ('{"bag":[1,2],"mix":[0,0]}', *OK),
        ('{"bag":null}', *OK),
        (r'{"b":{"a":1,"\u0061":2}}', *BAD),
    ]


def numeric():
    schema = b"""{"properties":{
        "q":{"type":["integer","null"],"multipleOf":0.25},
        "n":{"minimum":-1.10,"exclusiveMaximum":1.0000000000000001,"multipleOf":1e-2},
        "s":{"exclusiveMinimum":-2.125,"maximum":3.125},
        "m":{"multipleOf":0.123456789},
        "z":{"multipleOf":0.00000001},
        "w":{"multipleOf":99999999999999999}
    }}"""
    return schema, [
        ('{"q":1e308}', *OK),
        ('{"q":null}', *OK),
        ('{"q":-0.00e-10000}', *OK),
        ('{"q":-100e-3}', "integer", "/properties/q/type"),
        ('{"n":-1.10}', *OK),
        ('{"n":1}', *OK),
        ('{"n":-1.100000000000000001}', "minimum", "/properties/n/minimum"),
        (
            '{"n":1.0000000000000001}',
            "exclusiveMaximum",
            "/properties/n/exclusiveMaximum",
        ),
        ('{"n":0.0100000000000000001}', "multipleOf", "/properties/n/multipleOf"),
        ('{"n":"3e10001","s":false}', *OK),
        ('{"s":-2.125}', "exclusiveMinimum", "/properties/s/exclusiveMinimum"),
        ('{"s":3.125}', *OK),
        ('{"s":3.12500000000001}', "maximum", "/properties/s/maximum"),
        ('{"m":0.246913578}', *OK),
        ('{"m":1e308}', "multipleOf", "/properties/m/multipleOf"),
        ('{"z":-12391239123}', *OK),
        ('{"z":1e-10000}', "multipleOf", "/properties/z/multipleOf"),
        ('{"w":199999999999999998}', *OK),
        ('{"w":199999999999999999}', "multipleOf", "/properties/w/multipleOf"),
        ('{"ignored":1e+00010001}', *LIMIT),
        ('{"ignored":-0e-10001}', *LIMIT),
        ('{"ignored":1e10001}x', *BAD),
        ('{"ignored":1e00010000}', *OK),
    ]


def replay(work):
    drivers(work)
    cases, counts = pairs()
    metrics = {}
    packets = []
    for i in range(0, len(cases), 8):
        name = f"pairs{i // 8}"
        metrics[name] = measure_cases(
            work,
            work / name,
            b'{"type":"array","uniqueItems":true}',
            cases[i : i + 8],
            structural=True,
            packets=packets,
        )
    for name, fixture in (("values", values), ("numeric", numeric)):
        metrics[name] = measure_cases(work, work / name, *fixture(), structural=True)
    transfer = grouped_costs(packets)
    return g.encode(
        dict(release=PIN, observations=counts, groups=metrics, transfer=transfer)
    )


def grouped_costs(packets):
    import grouped

    reports, replies = zip(*packets, strict=True)
    report = reports[0]
    assert all(r == report for r in reports)
    binding = report["binding"]
    wire = grouped.join(list(replies), binding, report)
    for trusted in (None, report):
        assert grouped.split(wire, binding, trusted) == list(replies)
    separate = {key: sum(cost(p)[key] for p in replies) for key in cost(wire)}
    combined = cost(wire)
    assert all(combined[k] < separate[k] for k in separate)
    return dict(
        packets=len(packets), separate=separate, grouped=combined, wire=g.digest(wire)
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as base:
        receipt = replay(Path(base))
    if args.verify and receipt != args.verify.read_bytes():
        raise SystemExit("structural replay drift")
    sys.stdout.buffer.write(receipt)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("assertions required")
    main()
