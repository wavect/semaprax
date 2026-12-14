"""Attribute #946 ordinary invoice deltas in separate, instrumented private builds."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess
import tempfile

from scope import HERE, build, check_invocations


def instrument(root):
    replay = root / "src/cleanup_plan/replay"
    facts = replay / "expression_facts"
    arena = facts / "arena"

    def change(path, old, new):
        if path.is_symlink():
            raise ValueError(f"expected a private source file: {path}")
        source = path.read_text()
        if source.count(old) != 1:
            raise ValueError(f"expected a unique insertion point in {path}: {old}")
        path.write_text(source.replace(old, new))

    change(arena / "status.rs", "fn program()", "pub(super) fn program()")
    change(arena / "scope.rs", "pub(crate) fn scope_probe() {", """
pub(crate) fn scope_probe() {
    for (name, program) in [("small", fixture()), ("status", status::program()), ("alternating", alternating::alternating())] {
        eprintln!("BEGIN {name}");
        let (result, failed, used, first) = ledger::with_limit_usage_refusal(usize::MAX, || validate_program_context(&program));
        assert!(result.is_ok() && !failed && first.is_none());
        eprintln!("END {used}");
    }
}
fn original_probe() {""")
    signature = "    pub(super) fn arena_reserve_array<T>(&mut self, count: usize) -> Result<(), Failure> {"
    change(facts / "capacity.rs", signature, "    #[track_caller]\n" + signature + """
        if count > 0 {
            let at = std::panic::Location::caller();
            eprintln!("ARRAY {} {} {} {} {}", at.file(), at.line(), count, std::mem::size_of::<T>(), std::any::type_name::<T>());
        }""")
    for kind in ("reserve_bytes", "reserve_compact_bytes"):
        path = replay / "physical_budget.rs"
        source = path.read_text()
        start = source.index(f"    #[cfg(not(test))]\n    #[track_caller]\n    pub(super) fn {kind}(")
        header = source[start:source.index("        if bytes == 0 {", start)]
        change(path, header, header+'        if bytes > 0 { eprintln!("DEBIT {} {}", bytes, phase); }\n')
    expr = "        let bytes: usize = $bytes;\n        let phase: &str = $phase;"
    change(replay / "ordinary_receiving.rs", expr, expr+'\n        if bytes > 0 { eprintln!("SLOT {} {}", bytes, phase); }')

FIXTURES = {"small": "", "status": "-status", "alternating": "-alternating"}


def array_label(sources, file, number, ty):
    """Use the caller expression in this exact build, never a saved line number."""
    source = sources[Path(file).name][int(number) - 1]
    if "arena_reserve_array" not in source:
        raise ValueError(f"unrecognized reservation site {file}:{number}")
    if ty == "u8":
        label = re.search(r"SPARSE_\w+", source)
        if "SPARSE_OWNER_BYTES" in source:
            return "owner and initial reset"
        return label[0] if label else "other byte arrays"
    if "::arena::Node" in ty:
        return "node storage"
    if "::arena::Arena" in ty:
        return "arena headers"
    if "::CallFact" in ty:
        return "payload storage"
    raise ValueError(f"unrecognized array type {ty}")


def summarize(root, variant, stream):
    facts = root / "src/cleanup_plan/replay/expression_facts"
    sources = {p.name: p.read_text().splitlines()
               for p in (facts / "arena.rs", facts / "arena/invocation.rs")}
    result = {}
    active = None
    for raw in stream:
        line = raw.rstrip("\n")
        if line.startswith("BEGIN "):
            name = line[6:]
            if active or name not in FIXTURES or name in result:
                raise ValueError(f"unexpected fixture {name}")
            active, counts, charges = name, Counter(), Counter()
        elif active is None:
            if result or not line.startswith(("ARRAY ", "DEBIT ", "SLOT ")):
                raise ValueError(f"unexpected event outside replay: {line}")
            continue  # Fixture compilation precedes the measured replay.
        elif line.startswith("END "):
            total = int(line[4:])
            saved = (HERE / f"scope-{variant}{FIXTURES[active]}.txt").read_text()
            check_invocations(saved)
            ample = re.search(r"^invocation limit=.*? used=(\d+) ", saved, re.MULTILINE)
            if total != int(ample[1]) or sum(charges.values()) > total:
                raise ValueError(f"{variant} {active}: ledger mismatch")
            result[active] = total, counts, charges
            active = None
        else:
            if line.startswith("ARRAY "):
                _, file, number, count, width, ty = line.split(" ", 5)
                label = array_label(sources, file, number, ty)
                amount = int(count) * int(width)
            else:
                route, size, phase = line.split(" ", 2)
                if route not in ("DEBIT", "SLOT"):
                    raise ValueError(f"unexpected trace event: {line}")
                label, amount = f"{route} {phase}", int(size)
            counts[label] += 1
            charges[label] += amount
    if active or result.keys() != FIXTURES.keys():
        raise ValueError("incomplete replay trace")
    return result


def compare(baseline, candidate):
    rows = ["fixture\tphase\told_count\tnew_count\told_bytes\tnew_bytes\tdelta"]
    for name in FIXTURES:
        old, before, left = baseline[name]
        new, after, right = candidate[name]
        if new - old != sum(right.values()) - sum(left.values()):
            raise ValueError(f"{name}: unexplained ledger delta")
        for label in sorted(left.keys() | right.keys()):
            if (left[label], before[label]) != (right[label], after[label]):
                rows.append(f"{name}\t{label}\t{before[label]}\t{after[label]}\t"
                            f"{left[label]}\t{right[label]}\t{right[label] - left[label]}")
    return "\n".join(rows) + "\n"


def trace(work, comparison, variant):
    root, env = build(work, comparison, variant, instrument=instrument)
    with tempfile.TemporaryFile(dir=work, mode="w+t", encoding="utf-8") as events:
        subprocess.run([root / "target/debug/semaprax"], cwd=root, env=env,
                       stderr=events, check=True)
        events.seek(0)
        return summarize(root, variant, events)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scratch", type=Path)
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="opt946-trace.", dir=args.scratch.resolve()))
    print(work, flush=True)
    comparison = json.loads((HERE / "receipt.json").read_text())["sparse_comparison"]
    report = compare(trace(work, comparison, "baseline"), trace(work, comparison, "candidate"))
    (work / "attribution.tsv").write_text(report)
    print(report, end="")
