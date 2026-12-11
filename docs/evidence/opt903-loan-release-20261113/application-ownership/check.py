"""Check archived or replayed output, including the independent grouped destruction arms."""
import hashlib
import json
from pathlib import Path
import re
import sys


def only(lines, prefix):
    matches = [line for line in lines if line.startswith(prefix)]
    if len(matches) != 1:
        raise ValueError(f"expected exactly one {prefix!r}, found {len(matches)}")
    return matches[0]


def ordinary_construction(line):
    prefix = "CONSTRUCTION src/schedule.spx compact=false "
    if not line.startswith(prefix):
        return line
    pair = re.fullmatch(r"requested=(\d+) freed=(\d+)", line[len(prefix):])
    amounts = tuple(map(int, pair.groups()))
    assert amounts in {(32_038_105, 31_122_155), (32_048_897, 31_132_947)}
    return prefix + f"net={amounts[0] - amounts[1]}"


def observations(original, retained):
    cap = {}
    for case in ("catalog", "shift"):
        logged = (original / f"trace-{case}.log").read_text().splitlines()
        normal = (original / f"current-{case}.log").read_text().splitlines()
        refusal = only(logged, "OUTCOME ")
        assert refusal == only(normal, "OUTCOME ") and '"SPX-G171"' in refusal
        for trace in (logged, normal):
            assert trace.index("REACHED PROJECT CALLBACK") < trace.index("ENTER DERIVATION") < trace.index(refusal)
            assert "ENTER VERIFICATION" not in trace
        cap[case] = refusal
        if case == "catalog":
            first = only(logged, "TRACE FIRST request=40 left=8 ")
            assert 'floor=0 cap=67108864 stage=Some("HIR expression and type lowering")' in first
            assert 'src/hir/ids.rs:447:13' in first
            stack = "\n".join(logged[logged.index(first) + 1:logged.index(refusal)])
            frames = ["ExpressionId>::from_owned", "ExprPath>::expression_id_with", "::finish::finish_block"]
            assert [stack.index(frame) for frame in frames] == sorted(stack.index(frame) for frame in frames)
        else:
            costs = {}
            for line in logged:
                if line.startswith("TRACE MODE6 "):
                    row = dict(item.split("=") for item in line.split()[2:])
                    assert row["path"] not in costs
                    costs[row["path"]] = [int(row[k]) for k in ("full", "retained", "scratch")]
            assert len(costs) == 16
            retained_bytes = 0
            order = []
            for line in logged:
                if not line.startswith("TRACE ORDER "):
                    continue
                row = dict(item.split("=") for item in line.split()[2:])
                assert int(row["earlier"]) == len(order) and int(row["retained"]) == retained_bytes
                full, retained_cost, _ = costs[row["path"]]
                assert [full, retained_cost] == [int(row["full"]), int(row["add_retained"])]
                assert int(row["limit"]) == 64 * 1024**2
                order.append(row["path"])
                if retained_bytes + full > int(row["limit"]):
                    assert row["path"] == "src/response.spx" and len(order) == 7
                    break
                retained_bytes += retained_cost
            assert order[-1] == "src/response.spx" and retained_bytes == 59_547_011
            cap["mode_six_visit_through_refusal"] = order
            cap["mode_six_modules_full_retained_scratch"] = costs

    complete = {}
    shipping = (retained / "ship.log").read_text().splitlines()
    hashes = only(shipping, "CANDIDATE ").split()[1:]
    assert len(hashes) == 2 and only(shipping, "OUTCOME ") == "OUTCOME Ok(())"
    for mode in ("ordinary", "m6"):
        baseline = (retained / (mode + "-none-baseline.log")).read_text().splitlines()
        result = only(baseline, "COMPLETE CANDIDATE ")
        assert result.split()[2:] == hashes and only(baseline, "OUTCOME ") == "OUTCOME Ok(())"
        derive = baseline[baseline.index("ENTER DERIVATION") + 1:baseline.index(result)]
        verify = baseline[baseline.index("ENTER VERIFICATION") + 1:-1]
        if mode == "ordinary":
            derive = list(map(ordinary_construction, derive))
            verify = list(map(ordinary_construction, verify))
        assert derive == verify
        complete[mode] = {"derive_and_verify": derive}
        for target in ("request", "schedule"):
            arms = {}
            for order in ("intact", "forward", "reverse"):
                path = retained / f"{mode}-{target}-{order}.log"
                lines = path.read_text().splitlines()
                compact = str(mode == "m6").lower()
                target_filter = only(lines, f"FILTER src/{target}.spx compact={compact} ")
                before_drop = lines[lines.index("ENTER DERIVATION") + 1:lines.index(target_filter) + 1]
                if mode == "ordinary":
                    before_drop = list(map(ordinary_construction, before_drop))
                assert derive[:len(before_drop)] == before_drop
                releases = [line.split() for line in lines if line.startswith("RELEASE ")]
                assert len(releases) == len({row[1] for row in releases}) == 20
                net = sum(int(freed) - int(requested) for _, _, requested, freed in releases)
                assert net == int(only(lines, "MODULE_NET_FREED ").split()[1])
                assert lines[-1].startswith("MODULE_NET_FREED ")
                # Hash the complete drop observation, including every function
                # and field, independently of prior constructor activity.
                drop_lines = [s for s in lines if s.startswith(("ROWS ", "FUNCTION ", "RELEASE ", "MODULE_NET_FREED "))]
                drop_hash = hashlib.sha256(("\n".join(drop_lines) + "\n").encode()).hexdigest()
                current = {"net_release_bytes": net, "drop_observation_sha256": drop_hash}
                if order != "intact":
                    current["function_carrier"] = only(lines, "ROWS ")
                arms[order] = current
            assert len({arm["net_release_bytes"] for arm in arms.values()}) == 1
            complete[mode][target] = arms
    return {"cap64": cap, "retained128": complete, "candidate_project_and_workspace": hashes}


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: python3 check.py CAP64_LOG_DIR RETAINED128_LOG_DIR")
    expected = json.loads(Path(__file__).with_name("receipt.json").read_text())
    actual = observations(*map(Path, sys.argv[1:]))
    if expected["observations"] != actual:
        sys.exit("receipt mismatch")
    print("Both original-cap refusals, candidate digests, producer intervals and 12 drop receipts match.")


if __name__ == "__main__":
    main()
