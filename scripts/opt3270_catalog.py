"""Disposable x86-64 Catalog23 observer for #3270. Run outside the old checkout.

python3 -IB scripts/opt3270_catalog.py check [HISTORICAL_DIR]
python3 -IB scripts/opt3270_catalog.py apply HISTORICAL_DIR
# In that disposable checkout build only --test project, as in opt-controls.yml.
# Run its binary --exact CASE --test-threads=1 --format pretty --nocapture >LOG 2>&1
# CASE is printed by check. Preserve exit 101 and the original diagnostic.
python3 -IB scripts/opt3270_catalog.py report LOG

The two ceiling edits reproduce only the two paths selected by opt-controls.yml
from cap64.patch. Never apply the rest of that patch. No builds or commits
are performed here. Discard the modified checkout after the measurement.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

REV = "9cc96ec1a5d8adf0335c752cae7309af4f3d0df7"
TREE = "8a62d78e83f752d942188d7245bcb7071606d88e"
OWNER = "tests/project/standard_library/application_json/owned/catalog_scoped_records.rs"
CASE = ("standard_library::application_json::owned::catalog_scoped_records::"
        "typed_catalog_derives_codecs_and_preserves_all_23_functional_cases")
MARK = "OPT3270 "
PREFIX = "src/workspace_graph/"
FIELDS = ("plans fallback loans endpoints edges headers loan_capacity endpoint_capacity "
          "edge_capacity before starts kills after edge_live origins ends end_edges "
          "independent fallback_backing").split()

# Observe the actual two identity invoices, including the zero-inventory exit.
# Const TLS has no destructor, owns no data from the observed plan and resets
# immediately before the single call to the existing price function.
BACKING = """
std::thread_local! {
    pub(crate) static OPT3270: std::cell::Cell<Option<(bool, usize)>> =
        const { std::cell::Cell::new(None) };
}
"""

# slots 0..4 are counts, 5..17 are disjoint bytes, 18 is a subset of 17.
# The historical debug profile checks overflow. Require that mode explicitly.
OBSERVE = r"""
#[cfg(any(not(debug_assertions), not(target_pointer_width = "64")))]
compile_error!("OPT3270 requires the historical 64-bit debug build");

fn opt3270_add(t: &mut [usize; 19], p: &crate::loan_plan::LoanPlan, paid: usize) {
    use crate::loan_plan::{Loan, LoanEdge, LoanEndpoint, LoanPlan, LoanProgramPoint};
    use crate::hir::{PlaceProjection, PlaceProjection::*};
    use std::mem::{size_of, size_of_val};
    let identity = crate::loan_plan::owned_capacity::OPT3270.take();
    if p.loans.is_empty() {
        assert_eq!((paid, identity), (0, None));
        return;
    }
    let (fallback, backing) = identity.expect("missing actual identity charge");
    let mut row = [0usize; 19];
    row[0] = 1;
    row[1] = fallback as usize;
    row[2] = p.loans.len();
    row[3] = p.endpoints.len();
    row[4] = p.edges.len();
    row[5] = size_of::<LoanPlan>();
    row[6] = p.loans.capacity() * size_of::<Loan>();
    row[7] = p.endpoints.capacity() * size_of::<LoanEndpoint>();
    row[8] = p.edges.capacity() * size_of::<LoanEdge>();
    for e in &p.endpoints {
        row[9] += size_of_val(&*e.live_before);
        row[10] += size_of_val(&*e.starts);
        row[11] += size_of_val(&*e.kills);
        row[12] += size_of_val(&*e.live_after);
    }
    for e in &p.edges {
        row[13] += size_of_val(&*e.live);
    }
    for l in &p.loans {
        row[14] += l.origin.root.as_str().len()
            + l.origin.projections.capacity() * size_of::<PlaceProjection>();
        for proj in &l.origin.projections {
            row[14] += match proj {
                Field(f) => f.as_str().len(),
                VariantField { case, field } => case.as_str().len() + field.as_str().len(),
            };
        }
        row[15] += l.ends.capacity() * size_of::<LoanProgramPoint>();
        row[16] += l.end_edges.capacity() * size_of::<u16>();
    }
    row[17] = backing;
    if fallback { row[18] = backing; }
    assert_eq!(row[5..18].iter().sum::<usize>(), paid);
    for (slot, n) in t.iter_mut().zip(row) {
        *slot = slot.checked_add(n).unwrap();
    }
}

fn opt3270_emit(module: &str, kind: &str, selected: usize, t: &[usize; 19],
                requested: usize, left: usize, usable: usize, ok: bool) {
    use crate::loan_plan::{LoanEdge, LoanEndpoint, LoanId, LoanProgramPoint};
    use std::mem::size_of;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let ordinal = NEXT.fetch_add(1, Ordering::Relaxed);
    assert_eq!(t[5..18].iter().sum::<usize>(), requested);
    let layouts = [
        size_of::<LoanEndpoint>(), size_of::<LoanEdge>(),
        size_of::<(LoanProgramPoint, [u16; 4], Box<[LoanId]>)>(),
        size_of::<(LoanProgramPoint, [u16; 4], u32)>(),
        size_of::<(u16, u16, u32, u16)>(), size_of::<Box<[LoanId]>>(),
    ];
    // Direct locked stderr after reservation. No capture Vec, formatting
    // String, new identity inventory, or source-dependent retained storage.
    writeln!(std::io::stderr().lock(),
        "\nOPT3270 [{ordinal},{module:?},{kind:?},{selected},{t:?},{requested},{left},{usable},{ok},{layouts:?}]"
    ).unwrap();
}
"""

START = """    let mut selected = 0usize;
    let mut sidecars = 0usize;"""
PRICE = """            sidecars = sidecars
                .checked_add(extra_owned_bytes(item)?)
                .ok_or_else(limit_error)?;"""
RESERVE = """    crate::bounded_output::with_reservation_stage(
        crate::bounded_output::ReservationStage::RetainedLoanSidecars,
        || reserve_builder_structure(sidecars),
    )?;"""


def require(ok, message):
    if not ok:
        raise ValueError(f"OPT3270 drift: {message}")


def once(source, old, new):
    require(source.count(old) == 1, f"source anchor {old!r}")
    return source.replace(old, new)


def overlay(read):
    edits = {}
    path = "src/workspace_graph.rs"
    edits[path] = once(read(path), "MAX_BUILDER_BYTES: usize = 128 *",
                       "MAX_BUILDER_BYTES: usize = 64 *")
    path = PREFIX + "diagnostics.rs"
    edits[path] = once(once(read(path), "134217728", "67108864"),
                       "134_217_728", "67_108_864")

    path = "src/loan_plan/owned_capacity.rs"
    text = once(read(path), "    clone_capacity_bytes(plan)?.checked_add(shared_bytes)",
                "    OPT3270.set(Some((false, shared_bytes)));\n"
                "    clone_capacity_bytes(plan)?.checked_add(shared_bytes)")
    text = once(text, "    if count == 0 {", "    if count == 0 {\n"
                "        OPT3270.set(Some((true, 0)));")
    text = once(text, "    Some(bytes)\n}\n\npub(crate) fn proof_identities",
                "    OPT3270.set(Some((true, bytes)));\n"
                "    Some(bytes)\n}\n\npub(crate) fn proof_identities")
    edits[path] = text + BACKING

    for file, kind, anchor, plan in [
        ("retain_module", "authored", "loan_retention::authored_function(item, program, authored)",
         "item.loan_plan"),
        ("owned_generics", "instances", "retention::selected(program, programs, authored, item)",
         "item.function.loan_plan"),
    ]:
        path = PREFIX + file + ".rs"
        end = f"        |item| {anchor},\n        retained_output_only,"
        edits[path] = once(read(path), end, end + f'\n        program.module.as_str(), "{kind}", |item| &{plan},')

    path = PREFIX + "retained_vectors.rs"
    start = "pub(super) fn filter_owned_vec_accounted<T>(\n"
    text = read(path)
    require(text.count(start) == 1, "retention entry")
    head, body = text.split(start)
    body = once(body, "    retained_output_only: bool,\n) -> Result<Vec<T>,",
                "    retained_output_only: bool,\n    module: &str, kind: &str,\n"
                "    plan: fn(&T) -> &crate::loan_plan::LoanPlan,\n) -> Result<Vec<T>,")
    body = once(body, START, START + "\n    let mut totals = [0usize; 19];")
    body = once(body, PRICE, """            crate::loan_plan::owned_capacity::OPT3270.set(None);
            let paid = extra_owned_bytes(item)?;
            sidecars = sidecars.checked_add(paid).ok_or_else(limit_error)?;
            opt3270_add(&mut totals, plan(item), paid);""")
    body = once(body, RESERVE, """    let left = crate::bounded_output::active_remaining().unwrap();
    let usable = crate::bounded_output::active_usable_remaining().unwrap();
    let result = """ + RESERVE.strip().removesuffix("?;") + """;
    opt3270_emit(module, kind, selected, &totals, sidecars, left, usable, result.is_ok());
    result?;""")
    edits[path] = head + start + body + OBSERVE
    return edits


def prepare(root, apply):
    env = dict(os.environ, GIT_NO_LAZY_FETCH="1", GIT_OPTIONAL_LOCKS="0")

    def git(*args):
        return subprocess.check_output(
            ["git", "--no-replace-objects", "-C", root, *args], env=env, text=True, encoding="utf-8"
        ).strip()

    require(git("rev-parse", REV + "^{tree}") == TREE, "historical tree missing or changed")
    require(git("rev-parse", REV + ":" + OWNER) == "3aa213f0f140d1e2b1e237ea4e29056f4a1a838a",
            "Catalog23 owner")

    def read(path):
        return subprocess.check_output(
            ["git", "--no-replace-objects", "-C", root, "show", REV + ":" + path], env=env
        ).decode()

    require(f"fn {CASE.split('::')[-1]}()" in read(OWNER), "owner selector")
    edits = overlay(read)
    print("CASE", CASE)
    for name, text in edits.items():
        print(hashlib.sha256(text.encode()).hexdigest(), name)
    if apply:
        require(root != Path(__file__).resolve().parents[1], "use a separate disposable checkout")
        require(git("rev-parse", "--show-toplevel") == str(root), "expected checkout root")
        require(git("rev-parse", "HEAD") == REV, "wrong historical HEAD")
        require(not git("status", "--porcelain", "--untracked-files=all", "--ignored=matching"),
                "expected pristine disposable checkout")
        for path in [*edits, OWNER]:
            file = root / path
            require(file.resolve() == file and file.read_bytes() == read(path).encode(), path)
        for path, text in edits.items():
            (root / path).write_bytes(text.encode())


def report(log):
    lines = log.read_text().splitlines()
    rows = []
    layouts = None
    for line in lines:
        if not line.startswith(MARK):
            continue
        ordinal, module, kind, selected, counts, requested, left, usable, ok, sizes = json.loads(
            line[len(MARK):])
        require(ordinal == len(rows) and isinstance(module, str) and module, "group order")
        require(kind in ("authored", "instances") and type(ok) is bool, "group kind or outcome")
        require(all(type(n) is int and n >= 0 for n in
                    [ordinal, selected, requested, left, usable, *counts, *sizes]), "counters")
        require(len(counts) == len(FIELDS) and sum(counts[5:18]) == requested, "subtotal")
        require(counts[1] <= counts[0] <= selected and counts[18] <= counts[17], "subsets")
        require(usable <= left and ok == (requested <= usable), "reservation")
        require(not rows or rows[-1]["success"], "group after refusal")
        require(sizes == [80, 24, 40, 32, 12, 16], f"unexpected layouts {sizes}")
        layouts = sizes
        ep, edge, packed, pooled, pooled_edge, pool = sizes
        plans, _, _, endpoints, edges = counts[:5]
        require(counts[7] >= endpoints * ep and counts[8] >= edges * edge, "row capacity")
        # No credit for spare capacity, overlapping payloads, or duplicate IDs.
        rows.append(dict(module=module, group=kind, selected=selected, success=ok,
                         requested=requested, left=left, usable=usable, **dict(zip(FIELDS, counts)),
                         compact=endpoints * (ep - packed),
                         pooled=endpoints * (ep - pooled) + edges * (edge - pooled_edge) - plans * pool))
    require(rows and not rows[-1]["success"], "expected terminal sidecar refusal")
    last = rows[-1]
    require((last["requested"], last["left"], last["usable"]) == (501590, 312721, 312721),
            f"unexpected final group {last}")
    require(lines.count("running 1 test") == 1 and lines.count("    " + CASE) == 1
            and sum(line.startswith("test result: FAILED. 0 passed; 1 failed; 0 ignored;")
                    for line in lines) == 1, "wrong harness result")
    require(sum("SPX-G171" in line and "builder_bytes` exceeds 67108864" in line
                and "requested 501590 bytes with 312721 remaining and 0 reserved floor. "
                "Authenticated internal stage: retained loan sidecar capacity." in line
                for line in lines) == 1, "missing original refusal")
    gap = last["requested"] - last["usable"]
    print(json.dumps({
        "revision": REV, "owner": CASE, "groups": rows, "gap": gap,
        "layouts": dict(zip(("endpoint", "edge", "compact", "pooled_endpoint",
                             "pooled_edge", "pool_box"), layouts)),
        "optimistic_bytes": {
            key: {"earlier_successes": sum(row[key] for row in rows[:-1]),
                  "refused_group": last[key], "refused_group_minus_gap": last[key] - gap,
                  "all_reached_minus_gap": sum(row[key] for row in rows) - gap}
            for key in ("compact", "pooled")
        },
        "scope": ("Header estimates only. No replacement costs or later work included. "
                  "Earlier groups need not share one ledger. Fallback backing is part of independent. "
                  "Catalog23 refused before qualification."),
    }, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("operation", choices=("check", "apply", "report"))
    parser.add_argument("path", nargs="?", type=Path)
    args = parser.parse_args()
    if args.operation != "check" and not args.path:
        parser.error("apply and report require a path")
    if args.operation == "report":
        report(args.path)
    else:
        prepare((args.path or Path.cwd()).resolve(), args.operation == "apply")
