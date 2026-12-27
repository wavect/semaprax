"""Measure two production-layout owners in an authenticated disposable 64 MiB image.

The ordinary library build and the cfg(test) library can bill different
physical receiver sizes. Keep both records. Never add or subtract a delta
from either owner. The production overlay only reads the settled core result.
"""
import argparse
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure_opt903 as measurement
import opt3299_forecast as forecasts
import opt3372_catalog as catalog
import opt3387_shipping as shipping

BUILD = "src/workspace_graph/initial_report/build.rs"
PIN = "4eef9e1083258675d1b9900cca176805f8a35f95a716e17bafbf7b3fbb9176d4"
ANCHOR = b"        let (core, paid_refusal) = core.into_parts();"
# This is after with_limit_usage_refusal_site returned. Nothing is staged,
# allocated or printed by the observer inside the resolved-core ledger.
OBSERVE = b"""
        #[cfg(not(test))]
        if !overflowed || !retry_allowed || fallback_mode >= if allow_uncached_peak {
            6
        } else {
            expected_projection::cached_exact::MODE
        } {
            let first = refusal.map(|f| {
                let s = site.expect("refusal site");
                serde_json::json!({
                    "file": s.file(), "line": s.line(), "column": s.column(),
                    "requested": f.requested, "remaining": f.remaining, "floor": f.floor,
                    "stage": f.stage.expect("staged refusal").label()
                })
            });
            eprintln!("OPT3387 {}", serde_json::json!({
                "initial": active_builder_limit(), "consumed": consumed, "first": first
            }));
        }"""
require = catalog.require


def patch():
    source = catalog.git("show", f"HEAD:{BUILD}")
    require(catalog.sha(source) == PIN and source.count(ANCHOR) == 1, "settled core")
    return source, source.replace(ANCHOR, ANCHOR + OBSERVE)


def image(revision, directory, observed):
    log = (directory / "measure.log").read_bytes()
    catalog.owner(log)
    old, new = patch()
    require(not Path(BUILD).is_symlink() and Path(BUILD).read_bytes() == (new if observed else old),
            "terminal tap")
    # Only ever undo this script's exact one-file edit. Validate the rest
    # against the same immutable originals as the independent Catalog probe.
    if observed:
        require(catalog.git("rev-parse", "HEAD").decode().strip() == revision, "HEAD")
        Path(BUILD).write_bytes(old)
    catalog.image(revision, False)
    receipt = dict(revision=revision, owner_sha256=catalog.sha(log), before=PIN,
                   observed=catalog.sha(new), source=catalog.source_digest())
    path = directory / "shipping-image.json"
    if observed:
        require(json.loads(path.read_bytes(), object_pairs_hook=forecasts.unique) == receipt, "image")
    else:
        require(not directory.resolve().is_relative_to(Path.cwd()), "external receipt")
        with path.open("x") as out:
            print(json.dumps(receipt, sort_keys=True), file=out)
        Path(BUILD).write_bytes(new)
    return receipt


def observe(harness, compiler):
    label = "Catalog23"
    case = measurement.CASES[label]
    result = measurement.observe([harness, "--exact", case, "--test-threads=1", "--show-output",
                                  "--format", "pretty"], case)
    normal = measurement.observe([compiler, "check", "examples/catalog-normalizer-project/semaprax.toml"])
    print(f"## Original 64 MiB diagnostic image\n\n- {label} — {result}\n- Normalizer — {normal}\n")
    require("unexpected" not in result + normal, "shipping owners")


def original_site(row):
    # The observer inserts no lines in any reservation wrapper. Remap an
    # originating site inside the instrumented build function if needed.
    if (frame := catalog.external_frame(row)) is not None:
        return frame
    name, line, column = (row[k] for k in ("file", "line", "column"))
    source = catalog.git("show", f"HEAD:{name}")
    if name == BUILD:
        before = source[:source.index(ANCHOR)].count(b"\n") + 1
        if line > before:
            line -= OBSERVE.count(b"\n")
            require(line > before, "observer as caller")
    lines = source.splitlines()
    require(1 <= line <= len(lines) and 1 <= column <= len(lines[line-1]), "site bounds")
    return dict(file=name, line=line, column=column, text=lines[line-1].decode())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["apply", "observe", "settle", "report"])
    parser.add_argument("revision")
    parser.add_argument("directory", type=Path)
    parser.add_argument("binaries", nargs="*")
    args = parser.parse_args()
    root = args.directory
    require(len(args.binaries) == (2 if args.command == "observe" else 0), "arguments")
    if args.command == "observe":
        observe(*args.binaries)
    elif args.command == "report":
        report(args.revision, root)
    else:
        print(json.dumps(image(args.revision, root, args.command == "settle"), sort_keys=True))


def bind_layouts(observed, name, test_help):
    """Require the same entire static message before comparing distinct live layouts."""
    label = shipping.CLI if name == forecasts.NORMAL else name
    official = observed[label]["help"]
    require(official is not None and isinstance(test_help, str), "layout outcome")
    separator = "resolved-core phase first sticky ledger refusal:"
    require(test_help.partition(separator)[:2] == official.partition(separator)[:2], "static forecast")
    body = test_help
    if label == shipping.CLI:
        body, _, suffix = body.partition(" Reservation caller: ")
        require(suffix == f"{catalog.RUST_FN}:166:5."
                or re.fullmatch(catalog.SOURCE + r":[1-9][0-9]*:[1-9][0-9]*\.", suffix),
                "test-layout site")
    m = shipping.LIVE.fullmatch(body)
    require(m and m[8] in shipping.STAGES and 0 <= int(m[7]) <= int(m[6]) <= shipping.CAP
            and int(m[5]) + int(m[7]) > int(m[6]), "test-layout refusal")
    return official


def report(revision, root):
    image_receipt = json.loads((root / "shipping-image.json").read_bytes(),
                               object_pairs_hook=forecasts.unique)
    original = (root / "measure.log").read_bytes()
    trace = (root / "shipping.log").read_bytes()
    _, new = patch()
    require(image_receipt == dict(revision=revision, owner_sha256=catalog.sha(original), before=PIN,
                                 observed=catalog.sha(new), source=catalog.source_digest()), "shipping image")
    observed = shipping.read(original.decode(), trace.decode(), original_site)
    _, hashes = catalog.image(revision, True)
    receipt = dict(revision=revision, owner_sha256=catalog.sha(original), patch=hashes)
    require((root / "catalog-patch.json").read_text() == json.dumps(receipt, sort_keys=True) + "\n",
            "test-layout receipt")

    def live(name, test_help):
        return bind_layouts(observed, name, test_help)
    with (root / "forecast.log").open() as stream:
        rows = forecasts.read(stream, original.decode(), live=live)
    check = catalog.compare(catalog.owner(original), hashes, root / "catalog-trace.log",
                            root / "catalog-selected.log", live=live)
    require(observed[shipping.CLI]["outcome"] ==
            ("passed" if rows[1].get("outcome") == "manifest_check_passed" else "live_refused"),
            "owner outcome")
    print(json.dumps(dict(image=image_receipt, shipping_log_sha256=catalog.sha(trace),
                          shipping=observed, test_layout_catalog=check, forecasts=rows),
                     sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
