"""Recount historical measurements and optionally compare a fresh Linux replay."""

from pathlib import Path
from statistics import median
import sys

from common import PINNED_TOKENIZERS, dumps, file_sha256, strict_json
from exprc_pair import CASES, require
from native_isa import ADD_OFFSETS, CHAINS, HERE, RULES
from process_proof import STANDARD
from release_pair import receipts, verify


def records():
    return tuple(
        strict_json((HERE / f"native-isa-{key}.json").read_bytes(), key)
        for key in ("observations", "launches")
    )


def report(observed, launches):
    require(
        observed["schema"] == "semaprax.native-isa.v1"
        and observed["rules"] == file_sha256(HERE / "NativeISA.lean"),
        "instruction proof",
    )
    require(
        set(observed["axioms"]) == {"NativeISA." + n for n in RULES}, "rule inventory"
    )
    evidence = observed["comparison"]
    verify(evidence, launches)
    native = receipts()[0]["native"]["cases"]
    for row, item, old in zip(
        observed["cases"], evidence["cases"], native, strict=True
    ):
        require(
            row["name"] == item["name"]
            and item["semaprax_elf"] == {"bytes": row["bytes"], "sha256": row["image"]},
            "proved image",
        )
        helper = next((k for k in CHAINS if k in old["functions"]), None)
        if helper:
            _, offset, reg, initial, op, count, _, _, _ = CHAINS[helper]
            loads = [[offset, 5, reg, initial]]
            values = [initial]
            for k in range(count):
                if op == "plus":
                    loads.append([ADD_OFFSETS[k], 5, "rsi", 5 + k])
                    values.append(values[-1] + 5 + k)
                elif op == "times":
                    values.append(values[-1] * 9)
                else:
                    values.append(-values[-1])
        else:
            count = 0
            value = item["value"]
            loads = [[8, 7 if value < 0 else 5 if value else 2, "rsi", value]]
            values = [value]
            require(row["clear_offset"] == 8 + loads[0][1], "argument adjacency")
        require(
            row["helper"] == helper
            and row["applications"] == count
            and row["loads"] == loads
            and row["values"] == values
            and values[-1] == item["value"],
            "register chain",
        )
        require(
            set(row["axioms"]) == set(old["axioms"]) | {"releaseResult", "badLoad"}
            and all(row["axioms"][k] == a for k, a in old["axioms"].items()),
            "theorem inventory",
        )
        for deps in [*observed["axioms"].values(), *row["axioms"].values()]:
            require(set(deps) <= STANDARD, "unapproved axiom")
    rows = evidence["cases"]
    stats = [r["summary"] for r in launches["rounds"]]
    return {
        "cases": len(CASES),
        "arithmetic_applications": sum(
            row["applications"] for row in observed["cases"]
        ),
        "totals": {
            key: {
                unit: sum(row[key][unit] for row in rows)
                for unit in ["bytes", *PINNED_TOKENIZERS]
            }
            for key in ("input", "rattle_notation", "module")
        },
        "elf_bytes": {
            key: sum(row[key + "_elf"]["bytes"] for row in rows)
            for key in ("rattle", "semaprax")
        },
        "median_of_round_medians_ns": {
            label: median(s[key] for s in stats)
            for label, key in (
                ("rattle", "direct_median_ns"),
                ("semaprax", "folded_median_ns"),
                ("paired_delta", "median_delta_ns"),
            )
        },
        "case_rounds": {
            k: sum(s[k] for s in stats) for k in ("wins", "ties", "losses")
        },
    }


if __name__ == "__main__":
    observed, launches = records()
    print(dumps(report(observed, launches)).decode(), end="")
    replication = strict_json(
        (HERE / "native-isa-replication.json").read_bytes(), "replication"
    )
    require(dumps(replication) != dumps(launches), "duplicated launch record")
    print(dumps(report(observed, replication)).decode(), end="")
    if len(sys.argv) > 1:
        first, second = Path(sys.argv[1]).read_bytes().splitlines()
        require(
            first.startswith(b"ISA_TRACE ") and second.startswith(b"TIMING_TRACE "),
            "replay labels",
        )
        fresh = strict_json(first.removeprefix(b"ISA_TRACE "), "new proof")
        require(dumps(fresh) == dumps(observed), "deterministic replay drift")
        print(
            dumps(
                report(
                    fresh,
                    strict_json(second.removeprefix(b"TIMING_TRACE "), "new timings"),
                )
            ).decode(),
            end="",
        )
