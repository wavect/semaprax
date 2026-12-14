"""Attribute #946 ordinary invoice deltas in separate, instrumented private builds."""
import argparse
from collections import Counter
from hashlib import sha256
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


# Only these charges are added by the private sparse patch. Original operations
# still have to appear in the same order, even when their physical widths differ.
SPARSE_ONLY = {
    "owner and initial reset", "payload storage", "SPARSE_NODE_BYTES",
    "SPARSE_PAYLOAD_BYTES", "SPARSE_GROWTH_BYTES", "SPARSE_RESET_BYTES",
    "DEBIT expression-fact sparse entry lookup controls",
    "DEBIT expression-fact sparse payload lookup",
    "SLOT expression-fact sparse payload lookup",
}
RESIZED_BANKS = {
    "DEBIT invocation fact backing acquisition and returned receiver",
    "DEBIT invocation fact complete receiving and release banks",
    "DEBIT invocation status complete receiving and return banks",
    "DEBIT ordinary structure scratch release transport",
}


class Replay:
    """Stream the shared event sequence without keeping millions of rows in RAM."""

    def __init__(self, variant):
        self.variant = variant
        self.counts = Counter()
        self.charges = Counter()
        self.order = sha256()
        self.shared = 0

    def record(self, label, amount, *, elements=None):
        if amount <= 0 or not label.isprintable():
            raise ValueError(f"invalid reservation {label!r}: {amount}")
        self.counts[label] += 1
        self.charges[label] += amount
        if label in SPARSE_ONLY:
            if self.variant != "candidate":
                raise ValueError(f"sparse reservation on baseline: {label}")
            return
        # Compare growth targets, not the size of the arena or node type.
        units = elements if elements is not None else amount
        if label in RESIZED_BANKS:
            units = "resized"
        self.order.update(f"{label}\t{units}\n".encode())
        self.shared += 1

    def finish(self, name, total):
        saved = (HERE / f"scope-{self.variant}{FIXTURES[name]}.txt").read_text()
        if total != check_invocations(saved) or sum(self.charges.values()) > total:
            raise ValueError(f"{self.variant} {name}: ledger mismatch")
        if not self.shared or not self.counts["node storage"] or not self.counts["arena headers"]:
            raise ValueError(f"{self.variant} {name}: missing arena reservations")
        self.total = total
        return self


def array_label(sources, file, number, ty):
    """Use the caller expression in this exact build, never a saved line number."""
    lines = sources.get(Path(file))
    if not lines or not 1 <= int(number) <= len(lines):
        raise ValueError(f"invalid reservation location {file}:{number}")
    source = lines[int(number) - 1]
    site = re.search(r"arena_reserve_array::<(.+?)>\(", source)
    if not site:
        raise ValueError(f"unrecognized reservation site {file}:{number}")
    generic = site[1].replace("<'hir>", "")
    actual = ty.replace("<'_>", "")
    if generic == ty == "u8":
        label = re.search(r"SPARSE_\w+", source)
        if "SPARSE_OWNER_BYTES" in source:
            return "owner and initial reset"
        return label[0] if label else "other byte arrays"
    if generic == "Node" and actual.endswith("::arena::Node"):
        return "node storage"
    if generic in ("Self", "Arena") and actual.endswith("::arena::Arena"):
        return "arena headers"
    if generic == "Option<CallFact>" and actual.endswith("::CallFact>"):
        return "payload storage"
    raise ValueError(f"unrecognized array type {ty}")


def summarize(root, variant, stream):
    facts = root / "src/cleanup_plan/replay/expression_facts"
    sources = {}
    for path in (facts / "arena.rs", facts / "arena/invocation.rs"):
        sources[path.relative_to(root)] = sources[path.resolve()] = path.read_text().splitlines()
    result = {}
    widths = {}
    active = None
    for raw in stream:
        line = raw.rstrip("\n")
        if line.startswith("BEGIN "):
            name = line[6:]
            if active or name not in FIXTURES or name in result:
                raise ValueError(f"unexpected fixture {name}")
            if name != tuple(FIXTURES)[len(result)]:
                raise ValueError(f"unexpected fixture order: {name}")
            active, replay = name, Replay(variant)
        elif active is None:
            if result or not line.startswith(("ARRAY ", "DEBIT ", "SLOT ")):
                raise ValueError(f"unexpected event outside replay: {line}")
            continue  # Fixture compilation precedes the measured replay.
        elif line.startswith("END "):
            result[active] = replay.finish(active, int(line[4:]))
            active = None
        elif line.startswith("ARRAY "):
            _, file, number, count, width, ty = line.split(" ", 5)
            label = array_label(sources, file, number, ty)
            count, width = int(count), int(width)
            if count <= 0 or width <= 0 or (ty == "u8" and width != 1):
                raise ValueError(f"invalid array dimensions: {line}")
            if widths.setdefault(ty, width) != width:
                raise ValueError(f"inconsistent array width: {ty}")
            replay.record(label, count * width, elements=count)
        else:
            route, size, phase = line.split(" ", 2)
            if route not in ("DEBIT", "SLOT") or not phase.strip():
                raise ValueError(f"unexpected trace event: {line}")
            replay.record(f"{route} {phase}", int(size))
    if active or result.keys() != FIXTURES.keys():
        raise ValueError("incomplete replay trace")
    return result


def compare(baseline, candidate):
    rows = ["fixture\tphase\told_count\tnew_count\told_bytes\tnew_bytes\tdelta"]
    for name in FIXTURES:
        old, new = baseline[name], candidate[name]
        if old.shared != new.shared or old.order.digest() != new.order.digest():
            raise ValueError(f"{name}: shared reservation sequence changed")
        before, left = old.counts, old.charges
        after, right = new.counts, new.charges
        if new.total - old.total != sum(right.values()) - sum(left.values()):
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
