"""Reconcile the Catalog23 terminal core attempt in a disposable 64 MiB image.

Run ONLY after the uninstrumented measure_opt903.py owner and source controls.
From the root of that same disposable checkout, with pipefail and D outside it:

python3 -IB scripts/opt3372_catalog.py apply "$GITHUB_SHA" "$D/measure.log" "$D/catalog-patch.json"
name=cleanup_plan::replay::physical_storage::representative_measurements::applications::original_cap_catalog_trace
cargo test --locked --offline --color never -p semaprax --lib -- --ignored --exact "$name" --nocapture --test-threads=1 --format pretty 2>"$D/catalog-trace.log" | tee "$D/catalog-selected.log"
python3 -IB scripts/opt3372_catalog.py report "$GITHUB_SHA" "$D/measure.log" "$D/catalog-patch.json" "$D/catalog-trace.log" "$D/catalog-selected.log"

Discard the checkout afterwards. The report identifies the static reservation
caller for this revision only. It cannot establish the remaining work, total
shortfall, source-level owner or a prior revision's first refusal.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

CAP = 67_108_864
CASE = ("standard_library::application_json::owned::catalog_scoped_records::"
        "typed_catalog_derives_codecs_and_preserves_all_23_functional_cases")
SELECTOR = ("cleanup_plan::replay::physical_storage::representative_measurements::"
            "applications::original_cap_catalog_trace")
OWNER = "tests/project/standard_library/application_json/owned/catalog_scoped_records.rs"
GRAPH = "src/workspace_graph.rs"
HELP = "src/workspace_graph/diagnostics.rs"
VALIDATION = "src/workspace_graph/validation.rs"
LEDGER = "src/bounded_output.rs"
PINS = {
    GRAPH: "879f4e410d4db430e9af08e9c283006d9cfb60074a236d462b4e293d722d3c54",
    HELP: "53c49f1b3b4a39d329564062c37178b6666d81d4204a06bb8a94ddfcd507eb47",
    VALIDATION: "5f558b769ca9747a3ed4cc97c08aa8054c4a064e8744799b923d5888c06eb409",
    LEDGER: "b4502a53e40a6337ae9e680fd9b84027b6b76a8566ee7dbf606105a7c4e2c9d6",
    OWNER: "97bdb7397f168f96fa92eb4d5fe9dc04619fa11f62cfcaaafd0b00d8288ec36c",
    "tests/project/standard_library/application_json.rs":
        "90172e5d2082ddd3d7d67466cd1a7b2b5e4284ad1e97401f84db5b7aca91200b",
    "scripts/measure_opt903.py": "fe8b34a08d19fa98b412296c368b24f4a146edfb21375683dd7bb45af6e5dcae",
}
# One attribute line per forwarding function. The primitive and the first
# refusal writer already propagate their caller.
TRACK = {LEDGER: (341, 555), GRAPH: (5457,), VALIDATION: (483, 613, 629)}
ATTRIBUTE = b"#[cfg_attr(test, track_caller)]\n"


def require(condition, label):
    if not condition:
        raise ValueError(f"unmatched Catalog23 evidence: {label}")


def git(*args):
    return subprocess.check_output(["git", *args])


def sha(data):
    return hashlib.sha256(data).hexdigest()


def image(revision, patched):
    require(re.fullmatch("[0-9a-f]{40}", revision)
            and git("rev-parse", "HEAD").decode().strip() == revision, "HEAD")
    # The archived reader runs outside a pristine d57ffc5cb checkout. Only
    # that exact HEAD used the earlier validation and graph bytes.
    pins, track = PINS, TRACK
    if revision == "d57ffc5cbebd3d4e02c88e7d207b33f32bda0b55":
        pins = {**PINS,
                GRAPH: "24f8142044dedd6032a35575b21465b82ea526e369bb54a28d99882eb2017a79",
                VALIDATION: "a5b75dfa82ea52fe6e8b17d68f70af9f54d583acc34985fa5d957f9e5adafd15"}
        track = {**TRACK, GRAPH: (5455,)}
    changes = {GRAPH, HELP} | (set(track) if patched else set())
    require(set(git("diff", "--name-only", "HEAD").decode().splitlines()) == changes,
            "only the expected disposable edits")
    require(not git("ls-files", "--others", "--exclude-standard", "src", "tests", "examples"),
            "unexpected inputs")
    updated, hashes = {}, {}
    for path, digest in pins.items():
        current = Path(path)
        original = git("show", f"HEAD:{path}")
        require(sha(original) == digest and not current.is_symlink(), path)
        data = original
        if path == GRAPH:
            data = data.replace(b"MAX_BUILDER_BYTES: usize = 128 *", b"MAX_BUILDER_BYTES: usize = 64 *")
        if path == HELP:
            data = data.replace(b"builder_bytes` exceeds 134217728\";",
                                b"builder_bytes` exceeds 67108864\";")
            data = data.replace(b"MAX_BUILDER_BYTES == 134_217_728", b"MAX_BUILDER_BYTES == 67_108_864")
        lines = data.splitlines(keepends=True)
        for n in reversed(track.get(path, ())):
            require(b"fn " in lines[n - 1], (path, n))
            lines.insert(n - 1, ATTRIBUTE)
        after = b"".join(lines)
        require(current.read_bytes() == (after if patched else data), path)
        if path in track:
            updated[path] = after
            hashes[path] = {"cap64": sha(data), "tracked": sha(after), "insert_before": track[path]}
    return updated, hashes


def owner(log):
    text = log.decode()
    lines = text.splitlines()
    results = [line for line in lines if line.startswith(f"test {CASE} ... ")]
    require(len(results) == 1 and text.lstrip().startswith("running 1 test\ntest " + CASE), "owner")
    passed = results[0] == f"test {CASE} ... ok"
    status = "passed" if passed else "refused at 64 MiB (unqualified)"
    require([line for line in lines if line.startswith("- Catalog23 — ")]
            == [f"- Catalog23 — {status}"], "owner outcome")
    section = text.split("running 1 test\n")[1]
    require(section.count("test result: ") == 1, "owner summary")
    if passed:
        require("test result: ok. 1 passed; 0 failed; 0 ignored;" in section, "passed")
        return None
    require(results[0] == f"test {CASE} ... FAILED"
            and "test result: FAILED. 0 passed; 1 failed; 0 ignored;" in section
            and f"panicked at {OWNER}:100:6:" in section, "original generator refusal")
    prefix = ('called `Result::unwrap()` on an `Err` value: [Diagnostic { code: "SPX-G171", '
              'severity: Error, message: "Workspace Semantic Graph `builder_bytes` exceeds 67108864", '
              'path: None, span: None, help: Some("')
    errors = [line for line in section.splitlines() if line.startswith(prefix)]
    require(len(errors) == 1 and errors[0].endswith('") }]'), "one exact owner diagnostic")
    return errors[0][len(prefix):-len('") }]')]


# rust-lang/rust at the recorded rustc commit, library/core/src/ops/function.rs.
# Pin the official file digest and declaration, not a local sysroot. Never
# resolve, open or pass a caller-supplied external path to Git.
RUST_FN = "/rustc/8bab26f4f68e0e26f0bb7960be334d5b520ea452/library/core/src/ops/function.rs"
RUST_SHA256 = "de71bdb131d527fae027f1eb32fc98cbff261bdc471f6786bbd59d6759814cf3"
RUST_DECL = '    extern "rust-call" fn call_mut(&mut self, args: Args) -> Self::Output;'
# 1.97.1 and 1.98.0. Both upstream rust-lang/rust files have this exact
# declaration at 166:5. The latter also matches Homebrew's arm64 rust-src.
# Treat each key and its evidence as one unit, never separate allowlists.
RUST_FRAMES = {
    (RUST_FN, 166, 5): (RUST_SHA256, RUST_DECL),
    ("/rustc/88d9e12ae178fab0fb5cc050a94da85685d449ea/library/core/src/ops/function.rs", 166, 5):
        ("35369957f4544972df85e2778f15714e3afc4f6a010049f18817aa85eda1521d", RUST_DECL),
    # Homebrew emits its physical rust-src label. Compare as opaque text
    # only. Never resolve a path supplied in an observation.
    ("/opt/homebrew/Cellar/rust/1.98.0/lib/rustlib/src/rust/library/core/src/ops/function.rs", 166, 5):
        ("35369957f4544972df85e2778f15714e3afc4f6a010049f18817aa85eda1521d", RUST_DECL),
}
SOURCE = r"src/(?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_-]+\.rs"


# ReservationStage::label, excluding the placeholder for a missing stage.
STAGES = frozenset("""\
resolved core construction
compact validation inventory construction
uncached synthetic AST peak reservation
authored module signature validation
frontend checked module lookup
frontend selective function resolution
frontend resolved module retention
imported Vec instance inventory
resolved-core prebound
expected workspace edges
resolved call edges
workspace stub signatures
workspace declaration facts
retained workspace facts
resolved module directories
workspace edge proof
synthetic module construction
cached HIR validation
fresh HIR resolution
HIR expression and type lowering
HIR function loan plans
HIR instance loan plans
HIR function cleanup inventories
HIR instance cleanup inventories
HIR canonical cleanup plans
HIR yield profile validation
HIR final validation
canonical shared-loan storage preparation
loan candidate inventory
loan CFG expression discovery
loan CFG point directory construction
loan CFG edge construction
canonical loan directory append
loan ordered directory node allocation
loan vector backing allocation
resolved module retention
loan identity inventory
retained loan scratch allocation
retained loan sidecar capacity
""".splitlines())


def rust_frame(path, line, column):
    key = path, line, column
    require(type(path) is str and type(line) is int and type(column) is int
            and key in RUST_FRAMES, "unrecognized external frame")
    digest, declaration = RUST_FRAMES[key]
    return dict(file=path, line=line, column=column, text=declaration, external=True,
                symbol="core::ops::FnMut::call_mut", source_sha256=digest, inner_payer=None)


def external_frame(first):
    """Validate the raw event before mapping. Local sites still need source comparison."""
    require(type(first) is dict and first.keys() == {
        "file", "line", "column", "requested", "remaining", "floor", "stage"
    }, "raw refusal fields")
    path, line, column = first["file"], first["line"], first["column"]
    require(type(path) is str and type(line) is int and type(column) is int
            and 0 < line < 2**64 and 0 < column < 2**64, "site")
    require(all(type(first[k]) is int for k in ("requested", "remaining", "floor"))
            and 0 <= first["floor"] <= first["remaining"] <= CAP and 0 < first["requested"] < 2**64
            and first["requested"] > first["remaining"] - first["floor"]
            and type(first["stage"]) is str and first["stage"] in STAGES, "first refusal fields")
    if re.fullmatch(SOURCE, path):
        return None
    return rust_frame(path, line, column)


def mapped_site(first, hashes=None):
    if (frame := external_frame(first)) is not None:
        return frame
    path, line, column = first["file"], first["line"], first["column"]
    physical = Path(path).read_bytes().splitlines()
    require(1 <= line <= len(physical), "caller bounds")
    n = line
    offsets = TRACK.get(path, ()) if hashes is None else hashes.get(path, {}).get("insert_before", ())
    for insertion in offsets:
        require(n != insertion, "caller inside instrumentation")
        if n > insertion:
            n -= 1
    original = git("show", f"HEAD:{path}").splitlines()
    require(1 <= n <= len(original) and physical[line - 1] == original[n - 1]
            and column <= len(original[n - 1]), "same original caller")
    return dict(file=path, line=n, column=column, text=original[n - 1].decode())


def source_digest(root=Path("examples/catalog-scoped-record-successor")):
    h = hashlib.sha256()
    for path in sorted([root / "semaprax.toml", *(root / "src").iterdir()]):
        for value in (str(path.relative_to(root)).encode(), path.read_bytes()):
            h.update(len(value).to_bytes(8, "little"))
            h.update(value)
    return h.hexdigest()


def unique(pairs):
    result = dict(pairs)
    require(len(pairs) == len(result), "duplicate JSON key")
    return result


def compare(help_text, hashes, trace, selected, *, live=None):
    output = selected.read_text()
    require(output.count("running 1 test\n") == 1
            and output.count(f"test {SELECTOR} ... ok\n") == 1
            and output.count("test result: ok. 1 passed; 0 failed; 0 ignored;") == 1, "selector")
    rows = [line.removeprefix("OPT3372 ") for line in trace.read_text().splitlines()
            if line.startswith("OPT3372 ")]
    require(len(rows) == 1, "one trace")
    row = json.loads(rows[0], object_pairs_hook=unique)
    require(type(row) is dict and row.keys() == {
        "source", "canonical", "mode", "compiled", "initial", "prebound", "layouts",
        "maximum_consumed", "consumed", "help", "first"
    }, "raw observation fields")
    require(all(type(row[k]) is int and 0 <= row[k] <= CAP for k in (
        "initial", "consumed", "maximum_consumed", "prebound", "layouts", "mode"
    )), "raw observation counts")
    require(row["compiled"] == {p: m["tracked"] for p, m in hashes.items()}, "compiled source")
    require(row["source"] == source_digest() and re.fullmatch("[0-9a-f]{64}", row["canonical"]),
            "original and canonical sources")
    require(0 <= row["consumed"] <= row["maximum_consumed"] <= CAP, "settled debit")
    require(row["initial"] == CAP, "test ceiling")
    if live is None or help_text is None:
        require(row["help"] == help_text, "independent diagnostic")
    else:
        require(live("Catalog23", row["help"]) == help_text, "shipping diagnostic")
        # Only the test image's own refusal can explain its stage/debit rows.
        help_text = row["help"]
    if help_text is None:
        require(row["first"] is None, "generation succeeded")
        return dict(owner="passed", generation=row)
    match = re.match(r"live graph construction, not the static admission pre-charge, exceeded the budget: "
                     r"the pre-charge forecast (\d+) bytes for (\d+) module\(s\) and fit within 67108864,", help_text)
    require(match and 0 < int(match[1]) <= CAP and int(match[2]) > 0, "live pre-charge")
    f = row["first"]
    caller = mapped_site(f, hashes)
    if live is not None:
        require(row["prebound"] == int(match[1]) and row["mode"] == 6
                and row["consumed"] == CAP - f["remaining"], "settled test attempt")
    expected = (f"resolved-core phase first sticky ledger refusal: requested {f['requested']} bytes "
                f"with {f['remaining']} remaining and {f['floor']} reserved floor. "
                f"Authenticated internal stage: {f['stage']}.")
    require(help_text.count(expected) == 1 and f["requested"] + f["floor"] > f["remaining"],
            "first refusal")
    return dict(owner="refused", forecast=int(match[1]), modules=int(match[2]), generation=row,
                original_caller=caller)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["apply", "report"])
    parser.add_argument("revision")
    parser.add_argument("owner", type=Path)
    parser.add_argument("receipt", type=Path)
    parser.add_argument("logs", nargs="*", type=Path)
    args = parser.parse_args()
    patched = args.command == "report"
    require(len(args.logs) == (2 if patched else 0), "arguments")
    log = args.owner.read_bytes()
    diagnostic = owner(log)
    updated, hashes = image(args.revision, patched)
    receipt = dict(revision=args.revision, owner_sha256=sha(log), patch=hashes)
    serialized = json.dumps(receipt, sort_keys=True) + "\n"
    if not patched:
        require(not args.receipt.resolve().is_relative_to(Path.cwd()), "external receipt")
        with args.receipt.open("x") as out:
            out.write(serialized)
        for path, data in updated.items():
            Path(path).write_bytes(data)
        image(args.revision, True)
        print(serialized, end="")
    else:
        require(args.receipt.read_text() == serialized, "patch receipt")
        print(json.dumps({**receipt, **compare(diagnostic, hashes, *args.logs)}, sort_keys=True))


if __name__ == "__main__":
    main()
