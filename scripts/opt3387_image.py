"""Measure three production-layout owners in an authenticated disposable 64 MiB image.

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

SHIFT_PIN = "a0f27d07a63ab84043baef5bc172a33de0c6554e2d73d30f835e702910c18459"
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
            if programs.iter().any(|p| p.module == "shiftsim.request_schema") {
                eprintln!("OPT3401 {}", serde_json::json!({
                    "initial": active_builder_limit(), "consumed": consumed, "first": first,
                    "modules": programs.len(), "mode": fallback_mode, "forecast": resolve_builder_bytes
                }));
            } else {
                eprintln!("OPT3387 {}", serde_json::json!({
                    "initial": active_builder_limit(), "consumed": consumed, "first": first
                }));
            }
        }"""
require = catalog.require


def shift_binding():
    owner = Path(shipping.SHIFT_OWNER.split(":")[0])
    require(not owner.is_symlink() and catalog.sha(owner.read_bytes()) == SHIFT_PIN, "ShiftSim15 owner")
    source = catalog.source_digest(Path("examples") / forecasts.SHIFT)
    require(source == forecasts.OWNERS[forecasts.SHIFT][1], "ShiftSim15 source")
    return dict(selector=measurement.CASES[shipping.SHIFT], owner=SHIFT_PIN, source=source)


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
                   observed=catalog.sha(new), source=catalog.source_digest(), shift=shift_binding())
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
    rows = {}
    for label in (shipping.CAT, shipping.SHIFT):
        case = measurement.CASES[label]
        rows[label] = measurement.observe([harness, "--exact", case, "--test-threads=1", "--show-output",
                                           "--format", "pretty"], case)
    rows[shipping.CLI] = measurement.observe([compiler, "check", "examples/catalog-normalizer-project/semaprax.toml"])
    print("## Original 64 MiB diagnostic image\n")
    for label, result in rows.items():
        print(f"- {label} — {result}")
    require(all("unexpected" not in result for result in rows.values()), "shipping owners")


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


def test_caller(suffix):
    for path, line, column in catalog.RUST_FRAMES:
        if suffix == f"{path}:{line}:{column}.":
            return catalog.rust_frame(path, line, column)
    require(re.fullmatch(catalog.SOURCE + r":[1-9][0-9]*:[1-9][0-9]*\.", suffix), "test-layout site")
    return None


def bind_layouts(observed, name, test_help):
    """Require the same entire static message before comparing distinct live layouts."""
    label = {forecasts.SHIFT: shipping.SHIFT, forecasts.NORMAL: shipping.CLI}.get(name, name)
    require(label in observed and label in shipping.MODULES, "layout owner")
    official = observed[label]["help"]
    require(official is not None and isinstance(test_help, str), "layout outcome")
    separator = "resolved-core phase first sticky ledger refusal:"
    require(test_help.partition(separator)[:2] == official.partition(separator)[:2], "static forecast")
    body = test_help
    if label == shipping.CLI:
        body, _, suffix = body.partition(" Reservation caller: ")
        test_caller(suffix)
    m = shipping.LIVE.fullmatch(body)
    require(m and int(m[2]) == shipping.MODULES[label] and m[8] in shipping.STAGES
            and 0 <= int(m[7]) <= int(m[6]) <= shipping.CAP
            and int(m[6]) - int(m[7]) < int(m[5]) < 2**64, "test-layout refusal")
    return official


def archived_pair(revision, receipt, trace):
    # The sole earlier shipped pair has no ShiftSim tap. Its two locations
    # are outside BUILD. Never accept a missing panel on a new measurement.
    if revision != "d57ffc5cbebd3d4e02c88e7d207b33f32bda0b55":
        return False
    require(catalog.sha(receipt) == "ccca3e13f611cfd8f987a6b846f794ce66e113b372bf95ca6d57de1c1061c41c"
            and catalog.sha(trace) == "a988a4e30b3b7e94140462fb8da73ab762d5c5684abbec41df1b4b5cba8d14b4",
            "two-owner archive")
    return True


def report(revision, root):
    raw = (root / "shipping-image.json").read_bytes()
    image_receipt = json.loads(raw, object_pairs_hook=forecasts.unique)
    original = (root / "measure.log").read_bytes()
    trace = (root / "shipping.log").read_bytes()
    _, new = patch()
    old = "shift" not in image_receipt and archived_pair(revision, raw, trace)
    expected_image = dict(revision=revision, owner_sha256=catalog.sha(original), before=PIN,
                          observed=catalog.sha(new), source=catalog.source_digest())
    if old:
        expected_image["observed"] = "dac1694cbbf5ed825190e2a7122f852bf367811ac61d5983549044233590bed1"
    else:
        expected_image["shift"] = shift_binding()
    require(image_receipt == expected_image, "shipping image")
    observed = shipping.read(original.decode(), trace.decode(), original_site, require_shift=not old)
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
    if "test_layout_help" in rows[1]:
        suffix = rows[1]["test_layout_help"].partition(" Reservation caller: ")[2]
        if (site := test_caller(suffix)) is not None:
            rows[1]["test_layout_caller"] = site
    shipping.same_toolchain(observed, check.get("original_caller"), rows[1].get("test_layout_caller"))
    expected = {"codec_generation_and_owner_passed": "passed", "live_refused": "live_refused",
                "validation_forecast_refused": "static_refused", None: "static_refused"}
    if not old:
        require(observed[shipping.SHIFT]["outcome"] == expected.get(rows[0].get("outcome")),
                "ShiftSim15 outcome")
    require(observed[shipping.CLI]["outcome"] ==
            ("passed" if rows[1].get("outcome") == "manifest_check_passed" else "live_refused"),
            "owner outcome")
    print(json.dumps(dict(image=image_receipt, shipping_log_sha256=catalog.sha(trace),
                          shipping=observed, test_layout_catalog=check, forecasts=rows),
                     sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
