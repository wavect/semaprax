"""Audit OPT886/888 inputs or overlay one clean, disposable historical checkout.

No build or execution. Use one pinned Unix x86_64 Rust/Clang environment for
all four images. Run both printed selectors individually with --exact and
--show-output. A full pass requires one passing test each and matching SHA256
rows across images at four stages x four paths for valid, bytes and items.
An early refusal authenticates only the stages printed. These are corrected
external fixtures, never pristine shipping results or comparator cost evidence.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
TIPS = (
    "4624d6b6a6855d9230da3be673355ec497a626d5",
    "3f3f211de6e57ba51089f30218f48c7e0a70268b",
    "6d08c02f8f8247bb42af36bf83a862ba0d42d7c2",
    "cdb282bcb97857f4af53cbeff898f2b8fb1a7d1c",
)
PREFIX = "tests/native/string_settlement/"
VECTORS = PREFIX + "codec_allocation/string_vectors.rs"
COPIES = PREFIX + "bulk_utf8/copies.c"
SLOT = "src/codegen/native_emit/expression/vec_ops/string_slot.rs"
RUNTIME = "src/codegen/native_emit/string_views/owned_runtime.c"
CEILING = "src/workspace_graph.rs"
FILES = (
    "Cargo.lock", "Cargo.toml", "tests/native.rs", "tests/native/string_settlement.rs",
    "tests/native_owned_utf8_settlement_v1/allocations.c", "tests/support/native_fixture_stdio.c",
    PREFIX + "codec_allocation.rs", PREFIX + "bulk_utf8/semaprax.toml",
    PREFIX + "codec_allocation/allocator.c", PREFIX + "codec_allocation/probe.c",
    PREFIX + "codec_allocation/string_slot_copies.c", VECTORS, COPIES, SLOT, RUNTIME,
)
CASES = (
    "primitive_string_codec_reads_and_short_refusal_allocate_nothing_then_copy_final_string_once",
    "primitive_string_codec_actual_byte_and_item_plus_one_preflight_never_reserve_output",
)
OLD = b"str_len_bytes(first)==4usize && str_len_bytes(last)==2usize"
NEW = b"str_len_bytes(first)==4 && str_len_bytes(last)==2"
HOOK = b"static void *fixture_bulk_malloc(size_t size) {"
UNUSED = b"""/* Fault-injection probes include this observer for its copy counters and then
 * rebind malloc to their own fault allocator, leaving this hook unreferenced. */
__attribute__((unused)) """ + HOOK

# All observations are of bytes read back after writing, before the next
# authenticated load. No control flow, tariffs or generated C are replaced.
CHECKPOINT = b"""
    let checkpoint = |stage: &str| {
        use sha2::{Digest, Sha256};
        use semaprax::project::JsonCodecProfile::NestedResponseV2 as Response;
        let label = match (response, invalid) {
            (Response { max_string_bytes: 64, max_array_items: 256 }, false) => "valid",
            (Response { max_string_bytes: 6, max_array_items: 256 }, true) => "bytes",
            (Response { max_string_bytes: 64, max_array_items: 3 }, true) => "items",
            _ => panic!("unexpected native fixture policy"),
        };
        for path in ["semaprax.toml", "src/app.spx", "src/schema.spx", "src/tests.spx"] {
            let bytes = fs::read(root.join(path)).unwrap();
            let hash = Sha256::digest(&bytes).iter()
                .map(|byte| format!("{byte:02x}")).collect::<String>();
            eprintln!("OPT886_SOURCE {label} {stage} {path} {} {hash}", bytes.len());
        }
    };
    checkpoint("initial");"""
REQUEST = b"""
        checkpoint(if matches!(policy, project::JsonCodecProfile::NestedRequest { .. }) {
            "request"
        } else {
            "response"
        });"""
FINAL = b'\n    checkpoint("final");'


def require(ok, message):
    if not ok:
        raise ValueError(message)


def git(root, *args):
    return subprocess.check_output(["git", "--no-replace-objects", "-C", root, *args])


def once(source, old, new):
    require(source.count(old) == 1, f"missing or repeated anchor {old!r}")
    return source.replace(old, new)


def corrected(source):
    source = once(source, OLD, NEW)
    for anchor, extra in (
        (b"fs::write(root.join(path), canonical(source)).unwrap();\n    }", CHECKPOINT),
        (b'fs::write(root.join("src/schema.spx"), source).unwrap();', REQUEST),
        (b'fs::write(root.join("src/app.spx"), canonical(&app_v2(invalid))).unwrap();', FINAL),
    ):
        source = once(source, anchor, anchor + extra)
    return source


def inventory(tip):
    require(tip in TIPS, "unrecognized revision")
    rows = git(ROOT, "ls-tree", tip, "--", *FILES, CEILING).decode().splitlines()
    blobs = {}
    for row in rows:
        meta, name = row.split("\t")
        require(meta.startswith("100644 blob "), name)
        blobs[name] = meta.split()[2]
    require(set(blobs) == set(FILES) | {CEILING}, "missing historical fixture")
    limit = git(ROOT, "cat-file", "blob", blobs.pop(CEILING))
    require(b"pub(crate) const MAX_BUILDER_BYTES: usize = 64 * 1024 * 1024;" in limit.splitlines(),
            "not the historical cap")
    return blobs


def audit():
    pins = inventory(TIPS[0])
    for tip in TIPS[1:]:
        require(inventory(tip) == pins, f"input drift at {tip}")
    raw = {name: git(ROOT, "cat-file", "blob", oid) for name, oid in pins.items()}
    for case in CASES:
        require(raw[VECTORS].count(f"#[test]\nfn {case}()".encode()) == 1, case)
    overlay = {VECTORS: corrected(raw[VECTORS]), COPIES: once(raw[COPIES], HOOK, UNUSED)}
    # The exact hook annotation in c4620cfb7. Its later checkout is unnecessary.
    oid = subprocess.check_output(["git", "hash-object", "--stdin"], cwd=ROOT, input=overlay[COPIES])
    require(oid.strip() == b"cef40a32ece14cddd509a86ca1b394f329c5d847", "hook drift")
    return pins, raw, overlay


def install(root, revision, raw, overlay):
    root = root.resolve(strict=True)
    require(root != ROOT and Path(git(root, "rev-parse", "--show-toplevel").decode().strip()) == root,
            "supply a distinct disposable checkout root")
    head = git(root, "rev-parse", "HEAD").decode().strip()
    require(head in TIPS and revision in (head, head[:9]), "wrong checkout")
    require(not git(root, "status", "--porcelain", "--untracked-files=all"), "dirty checkout")
    for name in (*FILES, CEILING):
        path = root / name
        expected = raw[name] if name != CEILING else git(ROOT, "show", head + ":" + name)
        require(path.resolve() == path and path.read_bytes() == expected, f"checkout drift: {name}")
    for name, data in overlay.items():
        (root / name).write_bytes(data)
    print("overlaid", head)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="action", required=True)
    modes.add_parser("audit")
    apply = modes.add_parser("overlay")
    apply.add_argument("revision")
    apply.add_argument("checkout", type=Path)
    args = parser.parse_args()
    pins, raw, overlay = audit()
    print("64 MiB", *TIPS)
    for path in FILES:
        print(pins[path], path)
    for path, data in overlay.items():
        print("overlay sha256", sha256(data).hexdigest(), path)
    for case in CASES:
        print("string_settlement::codec_allocation::string_vectors::" + case)
    if args.action == "overlay":
        install(args.checkout, args.revision, raw, overlay)


if __name__ == "__main__":
    main()
