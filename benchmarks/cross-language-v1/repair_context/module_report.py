"""Recompute both launch comparisons from raw timings and verify the proof inventory."""

from pathlib import Path
from statistics import median
import sys

from common import dumps, file_sha256, strict_json
from exprc_pair import CASES, require
from module_replay import controls
from module_pair import verify
from process_proof import HERE, STANDARD
from release_report import report, records


def published():
    return tuple(
        strict_json((HERE / f"module-target-{name}.json").read_bytes(), name)
        for name in ("observations", "launches")
    )


def summarize(rounds):
    stats = [r["summary"] for r in rounds]
    return {
        "median_of_round_medians_ns": {
            label: median(s[key] for s in stats)
            for label, key in (
                ("baseline", "direct_median_ns"),
                ("module", "folded_median_ns"),
                ("paired_delta", "median_delta_ns"),
            )
        },
        "case_rounds": {
            k: sum(s[k] for s in stats) for k in ("wins", "ties", "losses")
        },
        "round_deltas_ns": [s["median_delta_ns"] for s in stats],
    }


def review(observed, launches):
    require(observed["schema"] == "semaprax.module-replay.v1", "module replay schema")
    require(observed["rejections"] == list(controls()), "refusal inventory")
    for n in (
        "ModuleTarget.lean",
        "ModuleDriver.lean",
        "HelperBranch.lean",
        "NativeISA.lean",
        "Packed.lean",
        "ProductionWasm.lean",
        "WasmRefinement.lean",
    ):
        require(observed["sources"][n] == file_sha256(HERE / n), "proof identity")
    verify(observed["comparison"], launches)
    isa, prior = records()
    require(report(isa, prior)["totals"] == observed["inputs"], "token replay")
    expected = {
        n: {"produced", "printsModule", "changed"}
        for n in [*(case[0] for case in CASES), "shared"]
    }
    branches = {
        row["name"]: {"fallthrough", *(f"call{i}" for i in range(row["applications"]))}
        for row in isa["cases"]
        if row["helper"]
    }
    for kind, names in [("modules", expected), ("branches", branches)]:
        require(set(observed[kind]) == set(names), "missing cases")
        for name, inventory in names.items():
            deps = observed[kind][name]["axioms"]
            require(
                set(deps) == inventory
                and all(set(x) <= STANDARD for x in deps.values()),
                "axioms",
            )
    return {
        "inputs": observed["inputs"],
        **{
            side: {
                "sizes": observed["comparison"]["sizes_against_" + side],
                **summarize(launches["against_" + side]),
            }
            for side in ("rattle", "release")
        },
    }


if __name__ == "__main__":
    observed, launches = published()
    print(dumps(review(observed, launches)).decode(), end="")
    if len(sys.argv) > 1:
        first, second = Path(sys.argv[1]).read_bytes().splitlines()
        require(
            first.startswith(b"MODULE_TRACE ") and second.startswith(b"LAUNCH_TRACE "),
            "replay labels",
        )
        fresh = strict_json(first.removeprefix(b"MODULE_TRACE "), "new proof")
        require(dumps(fresh) == dumps(observed), "deterministic replay drift")
        print(
            dumps(
                review(
                    fresh,
                    strict_json(second.removeprefix(b"LAUNCH_TRACE "), "new timings"),
                )
            ).decode(),
            end="",
        )
