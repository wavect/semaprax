"""Add a reversible first-refusal forwarding trace to the disposable #3387 image.

Use this script instead of opt3387_image.py for apply, observe and settle,
with identical arguments. Keep the existing report and run this script's
report separately. forwarding.log is the unfiltered combined transcript.
No compiler-side file or environment access. No inference from amounts.
"""
import argparse
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import opt3387_image as image
from opt3387_image import catalog, require, shipping

SCRATCH = "src/cleanup_plan/renewal_profile/ordinary/scratch.rs"
IDENTITY = "src/bounded_output/identity_reservation.rs"
MARK = "OPT3406 "
# Source pin, first and last signature lines, role. All edits to existing
# functions are line-neutral. No attribute on the actual reservation primitive,
# the dyn FnMut callback, required(), or any function propagating its site.
SITES = {
    SCRATCH: ("5b51c5d7c5168618cfe101cc5ec323b55175cc60d6937b8cf2099fc495ca2dfe", 40, 40, "scratch"),
    IDENTITY: ("5d67d57bb12fe7d5d3f6669a9ecb306ec0d651ed0c772835ef4a74e58c6e67e4", 73, 73, "identity"),
    "src/source_verify/funding.rs":
        ("40704347e7fe09224ffff2e634747a24e911e851c196743ba55f3f1d3c4ad87b", 129, 129, "source"),
    "src/hir/ids.rs":
        ("323bc3f47c59f258bda558690c8c3dec521a5835c3eb0f1887577857ed8374d1", 114, 117, "backing"),
    "src/hir/declaration_index/nominal_paid_values.rs":
        ("d05ab13b45e8aa328850f0e7afab076d1116849d44dc7c78ed8014e081dd22ee", 16, 16, "values"),
    "src/hir/declaration_index/nominal_construction.rs":
        ("7ed3056249138aea3b58a71b416f4afce90b41b4eeec0e75b474eb9405fa562a", 11, 11, "construction"),
    "src/hir/funded.rs":
        ("e8c53e4ea667d21182e0f11f430cd52abc198f629289d1aaa69cc42a92e0256a", 32, 32, "funded"),
}
# No change to Budget, ReservationRefusal, or any receiver. Hold only compiler
# locations while the relevant function is active. The live budget address
# distinguishes children and is never dereferenced or exported.
MODULE = b"""
pub(crate) mod opt3406 {
    use super::{Budget, ReservationSite, with_active};
    use std::cell::Cell;
    type Site = (&'static str, ReservationSite, Option<usize>);
    type Pair = [Option<Site>; 2];
    std::thread_local! {
        static ROOT: Cell<*const Budget> = const { Cell::new(std::ptr::null()) };
        static LIVE: Cell<Pair> = const { Cell::new([None; 2]) };
        static FIRST: Cell<Option<(usize, Pair)>> = const { Cell::new(None) };
    }
    pub(crate) struct Guard(Pair);
    impl Drop for Guard {
        fn drop(&mut self) { LIVE.set(self.0); }
    }
    pub(crate) fn enter(index: usize, role: &'static str, site: ReservationSite, bytes: Option<usize>) -> Guard {
        let mut current = LIVE.get();
        current[index] = Some((role, site, bytes));
        Guard(LIVE.replace(current))
    }
    pub(crate) fn begin() {
        let root = with_active(|b| std::ptr::from_ref(b.expect("core budget")));
        assert!(ROOT.replace(root).is_null());
        FIRST.set(None);
    }
    pub(super) fn note(budget: &Budget, bytes: usize) {
        if std::ptr::eq(ROOT.get(), budget) {
            assert!(FIRST.replace(Some((bytes, LIVE.get()))).is_none());
        }
    }
    pub(crate) fn finish() -> Option<(usize, Pair)> {
        assert!(!ROOT.replace(std::ptr::null()).is_null());
        FIRST.take()
    }
}
"""
# Printed immediately before the untouched historical marker. The owner
# transcript includes repeated successful attempts in some applications.
EXTRA = b""" let forwarding = opt3406.map(|(requested, pair)| {
    let calls = pair.map(|site| site.map(|(role, s, forwarded)| serde_json::json!({
        "role": role, "forwarded": forwarded, "file": s.file(), "line": s.line(), "column": s.column()
    })));
    serde_json::json!({"requested": requested, "calls": calls})
}); eprintln!("OPT3406 {}", serde_json::json!({"first": &first, "forwarding": forwarding}));""".replace(b"\n", b" ")


def after(source, token, body):
    require(source.count(token) == 1, "unique forwarding insertion")
    return source.replace(token, token + body)


def site_patch(path, source):
    pin, start, end, role = SITES[path]
    require(catalog.sha(source) == pin, path)
    lines = source.splitlines(keepends=True)
    require(b"fn " in lines[start - 1] and lines[end - 1].endswith(b"{\n"), "signature")
    lines[start - 1] = b"#[track_caller] " + lines[start - 1]
    index = 0 if path in (SCRATCH, IDENTITY) else 1
    amount = "Some(bytes)" if index == 0 else "None"
    guard = f' let _opt3406 = crate::bounded_output::opt3406::enter({index}, "{role}", std::panic::Location::caller(), {amount});'
    lines[end - 1] = lines[end - 1][:-1] + guard.encode() + b"\n"
    return b"".join(lines)


def patches():
    result = {}
    for path in SITES:
        src = catalog.git("show", f"HEAD:{path}")
        result[path] = src, site_patch(path, src)
    ledger = catalog.git("show", f"HEAD:{catalog.LEDGER}")
    require(catalog.sha(ledger) == catalog.PINS[catalog.LEDGER], "ledger")
    result[catalog.LEDGER] = ledger, after(
        ledger, b"if budget.first_refusal.get().is_none() {", b" opt3406::note(budget, length);") + MODULE
    _, tap = image.patch()
    new = after(tap, b"with_limit_usage_refusal_site(active_builder_limit(), || {",
                b" crate::bounded_output::opt3406::begin();")
    new = after(new, image.ANCHOR, b" let opt3406 = crate::bounded_output::opt3406::finish();")
    mark = b'if programs.iter().any(|p| p.module == "shiftsim.request_schema")'
    require(new.count(mark) == 1, "shipping marker")
    result[image.BUILD] = tap, new.replace(mark, EXTRA + b" " + mark)
    return result


def exact(changes, applied):
    allowed = {catalog.GRAPH, catalog.HELP, image.BUILD}
    require(set(catalog.git("diff", "--name-only", "HEAD").decode().splitlines()) ==
            (allowed | set(changes) if applied else allowed), "overlay inventory")
    for path, pair in changes.items():
        p = Path(path)
        require(not p.is_symlink() and p.read_bytes() == pair[int(applied)], path)


def binding(root, revision, changes):
    require(catalog.git("rev-parse", "HEAD").decode().strip() == revision, "HEAD")
    return dict(revision=revision, shipping_image=catalog.sha((root / "shipping-image.json").read_bytes()),
                owner=catalog.sha((root / "measure.log").read_bytes()),
                overlay={p: dict(before=catalog.sha(a), after=catalog.sha(b)) for p, (a, b) in changes.items()})


def canonical(data):
    return json.dumps(data, sort_keys=True, allow_nan=False)


def location(site, index):
    if site is None:
        return None
    require(type(site) is dict and site.keys() == {"role", "forwarded", "file", "line", "column"},
            "forwarding fields")
    file, line, column = (site[k] for k in ("file", "line", "column"))
    roles = [role for p, (_, _, _, role) in SITES.items() if int(p not in (SCRATCH, IDENTITY)) == index]
    require(site["role"] in roles and type(file) is str and re.fullmatch(catalog.SOURCE, file)
            and shipping.positive(line) and shipping.positive(column), "forwarding location")
    require(file != image.BUILD, "unexpected caller inside the terminal tap")
    source = catalog.git("show", f"HEAD:{file}")
    lines = source.decode().splitlines()
    require(line <= len(lines) and column <= len(lines[line-1]) and lines[line-1].strip(), "caller bounds")
    if file in SITES:
        require(line not in SITES[file][1:3], "instrumented signature as caller")
    text = lines[line-1]
    if index == 0:
        require(re.match(r"reserve\b", text[column-1:]) and shipping.positive(site["forwarded"]),
                "forwarding method")
    else:
        require(site["forwarded"] is None, "context only")
    return dict(site, text=text, sha256=catalog.sha(source))


def reconcile(event, first):
    require(type(event) is dict and event.keys() == {"first", "forwarding"}
            and canonical(event["first"]) == canonical(first), "paired refusal")
    data = event["forwarding"]
    if first is None:
        require(data is None, "forwarding on success")
        return None
    require(type(data) is dict and data.keys() == {"requested", "calls"}
            and shipping.positive(data["requested"]) and data["requested"] == first["requested"]
            and type(data["calls"]) is list and len(data["calls"]) == 2, "first charge")
    outer, context = [location(site, i) for i, site in enumerate(data["calls"])]
    if outer:
        require(outer["forwarded"] == data["requested"], "forwarding amount")
        # A refusal against the floor alone is recorded by poison(), after
        # reserve_optional returned false without selecting an overrun.
        if outer["role"] == "identity":
            expected = (101, 8) if first["requested"] > first["remaining"] else (97, 5)
            require(first["file"] == IDENTITY and (first["line"], first["column"]) == expected,
                    "identity wrapper")
        else:
            require(first["file"] != IDENTITY, "scratch wrapper")
    # Only an exact observed forwarding call is attributed. In particular,
    # an uninstrumented callback or another 24,672-byte charge stays unknown.
    return dict(forwarding=outer, enclosing=context, inner_payer=None)


def extract(raw):
    """Remove only a single adjacent extra record for each old marker."""
    clean, terminal = [], {}
    event = None
    completed = 0
    for line in raw.splitlines(keepends=True):
        if line.startswith(MARK):
            require(event is None, "duplicate trace")
            event = json.loads(line[len(MARK):], object_pairs_hook=shipping.unique)
            require(type(event) is dict, "trace")
            continue
        if line.startswith((shipping.ROW, shipping.SHIFT_ROW)):
            shift = line.startswith(shipping.SHIFT_ROW)
            label = shipping.SHIFT if shift else (shipping.CAT if completed == 0 else shipping.CLI)
            row = json.loads(line.split(" ", 1)[1], object_pairs_hook=shipping.unique)
            require(type(row) is dict and "first" in row, "shipping fields")
            if row["first"] is not None:
                catalog.external_frame(row["first"])
            terminal[label] = reconcile(event, row["first"])
            event = None
        require(event is None, "nonadjacent trace")
        completed += line.startswith("test result: ")
        clean.append(line)
    require(event is None, "truncated trace")
    return "".join(clean), terminal


def read(owner, raw):
    text, terminal = extract(raw)
    verified = shipping.read(owner, text, image.original_site, require_shift=True)
    results = {}
    for name, row in verified.items():
        trace = terminal.get(name)
        require((trace is None) == (row["first"] is None), "terminal attribution")
        results[name] = dict(outcome=row["outcome"], first=row["first"], trace=trace)
    return text, results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["apply", "observe", "settle", "report"])
    parser.add_argument("revision")
    parser.add_argument("directory", type=Path)
    parser.add_argument("binaries", nargs="*")
    args = parser.parse_args()
    action, rev, root = args.command, args.revision, args.directory
    require(len(args.binaries) == (2 if action == "observe" else 0), "arguments")
    require(root.is_absolute() and not root.resolve().is_relative_to(Path.cwd()), "external receipt")
    changes = patches()
    receipt, log = root / "forwarding-image.json", root / "forwarding.log"
    if action == "apply":
        image.image(rev, root, False)
        exact(changes, False)
        with receipt.open("x") as stream:
            print(canonical(binding(root, rev, changes)), file=stream)
        for path, (_, new) in changes.items():
            Path(path).write_bytes(new)
    bound = binding(root, rev, changes)
    require(receipt.read_bytes() == (canonical(bound) + "\n").encode(), "forwarding image")
    if action != "report":
        exact(changes, True)
    if action == "apply":
        print(canonical(bound))
        return
    if action == "observe":
        with redirect_stdout(io.StringIO()) as capture:
            image.observe(*args.binaries)
        with log.open("x") as stream:
            stream.write(capture.getvalue())
    raw = log.read_bytes()
    text, results = read((root / "measure.log").read_text(), raw.decode())
    if action == "observe":
        sys.stdout.write(text)
        return
    require((root / "shipping.log").read_bytes() == text.encode(), "shipping transcript")
    if action == "settle":
        for path, (before, _) in changes.items():
            Path(path).write_bytes(before)
        exact(changes, False)
        image.image(rev, root, True)
    print(canonical(dict(image=bound, forwarding_sha256=catalog.sha(raw),
                         shipping_sha256=catalog.sha(text.encode()), owners=results)))


if __name__ == "__main__":
    main()
