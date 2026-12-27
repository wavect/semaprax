"""Audit OPT886/888 inputs or overlay one clean, disposable historical checkout.

No build or execution. Use one pinned Unix x86_64 Rust/Clang environment for
all four images. Run both printed selectors individually with --exact and
--show-output. A full pass requires one passing test each and matching SHA256
rows across images at four stages x four paths for valid, bytes and items.
An early refusal authenticates only the stages printed. These are corrected
external fixtures, never pristine shipping results or comparator cost evidence.
Use audit --pair 888 to include both compatibility preimages and the decoder
repair. The overlay command selects the pair from the pinned revision.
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
AST = "src/ast.rs"
DECODER = "src/project/json_codec/decode_only.rs"
COMPATIBILITY = {
    AST: "1f22609bd6f96c7f15aad024c45c8fabb1785560",
    DECODER: "1471c22284cf87863feb7eb060a613dcc16bb69e",
}
METHOD = b"""    MethodCall {
        receiver: Box<Expr>,
        method: String,
        method_span: Span,
        type_arguments: Vec<Type>,
        args: Vec<Expr>,
    }"""
SUPER = b"""    SuperMethod {
        method: String,
        method_span: Span,
        args: Vec<Expr>,
    }"""
SCAN = b"""        ExprKind::MethodCall { type_arguments, .. }
        | ExprKind::SuperMethod { type_arguments, .. } => {
            closed &= type_arguments.iter().all(|t| !uses_type(t, variant))
        }"""
REPAIRED = b"""        ExprKind::MethodCall { type_arguments, .. } => {
            closed &= type_arguments.iter().all(|t| !uses_type(t, variant))
        }
        ExprKind::SuperMethod { .. } => {}"""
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


def decoder_overlay(ast, decoder):
    # SuperMethod has no type list. Its value arguments are already visited
    # by the outer expression walk, including nested MethodCall type lists.
    for shape in (METHOD, SUPER, b"ExprKind::SuperMethod { args, .. } => args.get(index),",
                  b"if let Some(child) = expression.child(next_child) {",
                  b"self.visit_call_nodes(&mut |expression| visit(expression));"):
        require(ast.count(shape) == 1, "unexpected historical AST shape")
    require(decoder.count(b"expr.visit_all_nodes(&mut |node| match &node.kind {") == 1,
            "unexpected historical decoder traversal")
    repaired = once(decoder, SCAN, REPAIRED)
    require(sha256(repaired).hexdigest() == "5007d23027e20e8cc50737bee8db72b03a9665379f815f7e4532453b1b28cf77",
            "unexpected #888 decoder output")
    return repaired


def decoder_inputs(tip):
    require(tip in TIPS[2:], "decoder compatibility is restricted to #888")
    rows = git(ROOT, "ls-tree", tip, "--", *COMPATIBILITY).decode().splitlines()
    expected = [f"100644 blob {oid}\t{name}" for name, oid in COMPATIBILITY.items()]
    require(rows == expected, f"historical AST or decoder drift at {tip}")
    return {name: git(ROOT, "cat-file", "blob", oid) for name, oid in COMPATIBILITY.items()}


def audit(pair="886"):
    require(pair in ("886", "888"), "unknown pair")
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
    if pair == "888":
        before, after = map(decoder_inputs, TIPS[2:])
        require(before == after, "different #888 compatibility inputs")
        pins.update(COMPATIBILITY)
        raw.update(before)
        overlay[DECODER] = decoder_overlay(raw[AST], raw[DECODER])
    return pins, raw, overlay


def validate_overlay(head, raw, overlay):
    require(head in TIPS, "wrong checkout")
    names = {VECTORS, COPIES}
    if head in TIPS[2:]:
        names.add(DECODER)
        original = decoder_inputs(head)
        require(all(raw.get(name) == data for name, data in original.items()),
                "incorrect #888 preimage")
        require(overlay.get(DECODER) == decoder_overlay(original[AST], original[DECODER]),
                "incorrect #888 decoder repair")
    require(set(raw) == set(FILES) | (set(COMPATIBILITY) if head in TIPS[2:] else set()),
            "incorrect preimage inventory")
    require(set(overlay) == names, "wrong overlay for revision")


def install(root, revision, raw, overlay):
    root = root.resolve(strict=True)
    require(root != ROOT and Path(git(root, "rev-parse", "--show-toplevel").decode().strip()) == root,
            "supply a distinct disposable checkout root")
    head = git(root, "rev-parse", "HEAD").decode().strip()
    require(head in TIPS and revision in (head, head[:9]), "wrong checkout")
    require(not git(root, "status", "--porcelain", "--untracked-files=all"), "dirty checkout")
    validate_overlay(head, raw, overlay)
    for name in (*raw, CEILING):
        path = root / name
        expected = raw[name] if name != CEILING else git(ROOT, "show", head + ":" + name)
        require(path.resolve() == path and path.read_bytes() == expected, f"checkout drift: {name}")
    for name, data in overlay.items():
        (root / name).write_bytes(data)
    print("overlaid", head)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="action", required=True)
    modes.add_parser("audit").add_argument("--pair", choices=("886", "888"), default="886")
    apply = modes.add_parser("overlay")
    apply.add_argument("revision")
    apply.add_argument("checkout", type=Path)
    args = parser.parse_args()
    if args.action == "audit":
        pair = args.pair
    else:
        pair = "888" if any(args.revision in (tip, tip[:9]) for tip in TIPS[2:]) else "886"
    pins, raw, overlay = audit(pair)
    print("64 MiB", *TIPS)
    for path in (*FILES, *(COMPATIBILITY if pair == "888" else ())):
        print(pins[path], path)
    for path, data in overlay.items():
        print("overlay sha256", sha256(data).hexdigest(), path)
    for case in CASES:
        print("string_settlement::codec_allocation::string_vectors::" + case)
    if args.action == "overlay":
        install(args.checkout, args.revision, raw, overlay)


if __name__ == "__main__":
    main()
