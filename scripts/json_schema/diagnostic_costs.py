"""Reconcile mixed-schema packets and message costs with the live replay."""

import argparse
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from diagnostic_batch import mixed_packet, expand_mixed  # noqa: E402
from diagnostics import expand, packet  # noqa: E402
from verify_diagnostics import probes, transfer, entry, cost, g  # noqa: E402


def measure(raw):
    saved = json.loads(raw)
    assert set(saved) == set(probes.GROUPS) and g.encode(saved) == raw
    inputs, results, rendered = [], [], []
    totals = {}
    for name in sorted(saved):
        group = saved[name]
        report = group["report"]
        schema, cases = probes.GROUPS[name]
        assert report["schema"] == g.digest(g.encode(schema))
        _, records = entry(report["errors"], cases)
        assert group["cases"] == records
        checks = transfer(report, records)
        assert checks == group["transfer"]
        for key in (
            "table",
            "first_sparse",
            "expanded",
            "indexed",
            "individual",
            "grouped",
        ):
            row = totals.setdefault(key, {})
            for unit, value in checks[key].items():
                row[unit] = row.get(unit, 0) + value
        for record in records:
            doc = record["input"].encode("utf-8")
            words = record["expected_words"] + [0]
            args = (report, report["binding"], doc)
            rendered.append(expand(packet(report, doc, words), *args))
            inputs.append(args)
            results.append(words)
    mixed = mixed_packet(inputs, results)
    output = expand_mixed(mixed, inputs)
    assert output == b"".join(rendered)
    totals["mixed"] = cost(mixed)
    return dict(
        capture=g.digest(raw),
        schemas=len(saved),
        documents=len(inputs),
        failures=sum(len(w) - 1 for w in results),
        multi=sum(len(w) > 2 for w in results),
        accepted=sum(w == [0] for w in results),
        mixed=g.digest(mixed),
        rendered=g.digest(output),
        max_steps=max(group["steps"] for group in saved.values()),
        totals=totals,
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    result = g.encode(measure((HERE / "local-diagnostics.json").read_bytes()))
    if args.verify and result != args.verify.read_bytes():
        raise SystemExit("diagnostic transfer drift")
    sys.stdout.buffer.write(result)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("assertions required")
    main()
