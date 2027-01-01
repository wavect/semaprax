//! Read-only String operations read a named owner or `str` view in place.
//!
//! Results and failures are the same on every engine, every native allocation
//! settles, and the native allocation counts show which operands are copied: an
//! operand that a later argument could change still is.
use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::cleanup_plan::{CleanupTransition, StorageId};
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{format, graph, hir, parse, verify, wasm};
use serde_json::Value;
use std::path::Path;

const SOURCE: &str = r#"module test.operand_reads;

@id("reads.owned") fn owned() -> i64
{
    let text = " key=17 ";
    let trimmed = string_trim(text);
    let at = string_find(trimmed, "=", 0);
    let amount = match string_to_i64(string_slice(trimmed, at + 1, string_len(trimmed))) { Option::Some { value } => value, Option::None {} => 0, };
    amount * 1000 + at * 100 + string_byte_at(text, string_find(text, "k", 0)) - 100
}
@id("reads.count") fn count(text: borrow str) -> i64
{
    let mut at = 0;
    let mut lines = 0;
    while string_byte_at(string_from_str(text), at) != 46 {
        let end = string_find(text, ";", at);
        lines = lines * 10 + string_len(string_slice(text, at, end));
        at = end + 1;
        0
    }
    if string_starts_with(text, "ab") && string_contains(text, "é") { lines * 1000 + string_len_chars(text) } else { 0 }
}
@id("reads.view") fn view() -> i64
{
    let owner = "ab;cde;é;.";
    count(string_as_str(owner)) + string_len(owner)
}
@id("reads.same") fn same() -> i64
{
    let text = "abab";
    string_find(text, text, 0) + string_compare(text, text) + if string_starts_with(text, text) { 7 } else { 0 }
}
@id("reads.replaced") fn replaced() -> i64
{
    let mut text = "b";
    string_find(text, { text = string_concat(text, "a"); "a" }, 0) * 10 + string_len(text)
}
@id("reads.grown") fn grown() -> i64
{
    let mut text = "";
    let mut sum = 0;
    for i in 0..5 {
        text = string_concat(text, string_from_i64(i));
        sum = sum * 10 + string_find(text, string_from_i64(i), 0);
        0
    }
    sum
}
@id("reads.fails") fn fails() -> i64
{
    let text = "short";
    string_len(string_slice(text, 0, 99)) + string_len(text)
}
@id("reads.later_fails") fn later_fails() -> i64
{
    let text = "short";
    string_byte_at(text, 1 / (string_len(text) - 5))
}
@id("app.main") fn main() -> i64 { owned() }
"#;

/// Identity, observation, and native allocations of one call. With a copy per
/// operand the counts were 11, 21, 7, 6, 17, 2 and 3.
const CASES: &[(&str, &str, usize)] = &[
    ("reads.owned", "ok|17307", 5),
    ("reads.view", "ok|232021", 9),
    ("reads.same", "ok|7", 1),
    ("reads.replaced", "ok|-8", 4),
    ("reads.grown", "ok|1234", 7),
    ("reads.fails", "semaprax.text.v1|1", 1),
    ("reads.later_fails", "semaprax.arithmetic.v1|4", 1),
];

fn program() -> semaprax::ast::Program {
    let ast = parse(SOURCE, Path::new("operand-reads.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    ast
}

#[test]
fn operand_reads_survive_a_round_trip_and_reject_a_forged_owner() {
    let ast = program();
    let canonical = format::canonical(&ast);
    let round = parse(&canonical, Path::new("operand-reads.spx")).unwrap();
    assert_eq!(canonical, format::canonical(&round));
    graph::verify_json(&round, &graph::to_json(&round).unwrap()).unwrap();
    let resolved = hir::resolve(&round).unwrap();
    hir::validate(&resolved).unwrap();

    // A plan that claims an owner for an operand read in place, or that forgets
    // the owner of an operand still copied, is refused.
    let initialized = |function: &hir::ResolvedFunction| {
        function
            .cleanup_plan
            .blocks
            .iter()
            .flat_map(|block| &block.transitions)
            .filter(|transition| {
                matches!(transition, CleanupTransition::Initialize { destination, .. }
                if matches!(destination.storage, StorageId::Temporary(_)))
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    let same = position(&resolved, "reads.same");
    assert_eq!(initialized(&resolved.functions[same]).len(), 1);
    let mut forged = resolved.clone();
    let function = &mut forged.functions[same];
    let read = function
        .cleanup_plan
        .slots
        .iter()
        .map(|slot| slot.storage.clone())
        .find(|storage| {
            matches!(storage, StorageId::Temporary(_))
                && !initialized(&resolved.functions[same])
                    .iter()
                    .any(|transition| {
                        matches!(transition, CleanupTransition::Initialize { destination, .. }
                        if destination.storage == *storage)
                    })
        })
        .unwrap();
    let StorageId::Temporary(at) = &read else {
        unreachable!()
    };
    let mut claimed = initialized(&resolved.functions[same]).remove(0);
    let CleanupTransition::Initialize {
        at: site,
        destination,
        ..
    } = &mut claimed
    else {
        unreachable!()
    };
    *site = at.clone();
    destination.storage = read.clone();
    function.cleanup_plan.blocks[0].transitions.push(claimed);
    assert!(hir::validate(&forged).is_err());

    let mut forgotten = resolved.clone();
    let replaced = position(&resolved, "reads.replaced");
    for block in &mut forgotten.functions[replaced].cleanup_plan.blocks {
        if let Some(index) = block.transitions.iter().position(|transition| {
            matches!(transition, CleanupTransition::Initialize { destination, .. }
                if matches!(destination.storage, StorageId::Temporary(_)))
        }) {
            block.transitions.remove(index);
            break;
        }
    }
    assert!(hir::validate(&forgotten).is_err());
}

fn position(program: &hir::ResolvedProgram, id: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| function.id.as_str() == id)
        .unwrap()
}

#[test]
fn operand_reads_in_the_reference_interpreter() {
    let canonical = format::canonical(&program());
    let fixture = Fixture::new(&canonical);
    for (id, expected, _) in CASES {
        let options = InterpreterOptions::default();
        let result = interpreter::interpret(&fixture.source, id, &[], &options)
            .or_else(|_| {
                interpreter::internal_strings::interpret(&fixture.source, id, &[], &options)
            })
            .unwrap();
        let envelope: Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        let observed = if outcome["kind"] == "returned" {
            format!("ok|{}", outcome["value"].as_str().unwrap())
        } else {
            assert_eq!(outcome["kind"], "failed", "{}", result.envelope);
            format!(
                "{}|{}",
                outcome["status"]["domain_id"].as_str().unwrap(),
                outcome["status"]["code"].as_u64().unwrap()
            )
        };
        assert_eq!(&observed, expected, "{id}");
    }
    fixture.cleanup();
}

/// An operand that a later operand takes or replaces is its own copy, taken
/// before the later operand runs, in a comparison as in a call: issue 3033
/// read these as use after move, and each is the value of the plain reading.
/// A block that ends in an owner is a read of that owner too, so the owner
/// is still there afterwards.
#[test]
fn an_operand_that_a_later_operand_takes_keeps_its_own_copy() {
    for (body, expected) in [
        ("    if s == show(s) { 1 } else { 2 }", "2"),
        ("    if s < show(s) { 1 } else { 2 }", "1"),
        ("    string_compare(s, show(s))", "-1"),
        ("    string_find(s, show(s), 0) + string_len(r.name)", "2"),
        (
            "    if string_starts_with(s, show(s)) { 1 } else { 2 }",
            "2",
        ),
        ("    if r.name == show(r.name) { 1 } else { 2 }", "2"),
        (
            "    let mut m: Map<string, i64> = map_new(8);\n    m[s] = eat(s);\n    map_len(m)",
            "1",
        ),
        (
            "    let a = { s } == \"x\";\n    eat(s) + if a { 1 } else { 0 }",
            "9",
        ),
    ] {
        let source = format!(
            "module test.operand_copies;\n\n@id(\"h.rec\")\nrecord Rec {{ @id(\"h.rec.name\") name: string, @id(\"h.rec.n\") n: i64, }}\n\n@id(\"h.eat\")\nfn eat(text: string) -> i64\n{{\n    string_len(text)\n}}\n\n@id(\"h.show\")\nfn show(text: string) -> string\n{{\n    string_concat(text, \"!\")\n}}\n\n@id(\"h.run\")\nfn run() -> i64\n{{\n    let s = string_from_i64(123456789);\n    let r = Rec {{ name: \"abc\", n: 4 }};\n{body}\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    run()\n}}\n"
        );
        let ast = parse(&source, Path::new("operand-copies.spx")).unwrap();
        let diagnostics = verify::verify(&ast);
        assert!(
            !diagnostics.iter().any(|item| item.severity.is_error()),
            "{source}\n{diagnostics:?}"
        );
        hir::validate(&hir::resolve(&ast).unwrap()).unwrap();
        let fixture = Fixture::new(&format::canonical(&ast));
        let options = InterpreterOptions::default();
        let result = interpreter::interpret(&fixture.source, "h.run", &[], &options)
            .or_else(|_| {
                interpreter::internal_strings::interpret(&fixture.source, "h.run", &[], &options)
            })
            .unwrap();
        let envelope: Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        assert_eq!(outcome["kind"], "returned", "{}", result.envelope);
        assert_eq!(outcome["value"].as_str().unwrap(), expected, "{source}");
        fixture.cleanup();
    }
    // The other order is a use after the move.
    let source = "module test.operand_order;\n\n@id(\"h.show\")\nfn show(text: string) -> string\n{\n    string_concat(text, \"!\")\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    let s = string_from_i64(1);\n    if string_starts_with(show(s), s) { 1 } else { 2 }\n}\n";
    let ast = parse(source, Path::new("operand-order.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(
        diagnostics.iter().any(|item| item.code == "SPX-O101"),
        "{diagnostics:?}"
    );
}

#[test]
fn operand_reads_settle_natively_with_exact_allocation_counts() {
    if !command_available("clang") {
        return;
    }
    let generated = semaprax::codegen::emit_c(&program()).unwrap();
    let mut probe = format!(
        "{}\n{}\n{generated}\n#undef malloc\n#undef free\nint main(void) {{\nREQUIRE(fixture_binary_stdout());\nstruct spx_status_entry entries[32]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));\n",
        include_str!("../support/native_fixture_stdio.c"),
        include_str!("../native_owned_utf8_settlement_v1/allocations.c")
    );
    let mut expected = String::new();
    for (id, observation, allocations) in CASES {
        let symbol = crate::native_names::declaration(id);
        probe.push_str(&format!(
            r#"{{
    int64_t value=INT64_MIN;
    size_t before=fixture_allocations;
    spx_status_token token={symbol}(&context,&value);
    if(token==0) {{ (void)printf("{id}|ok|%lld",(long long)value); }}
    else {{
        const struct spx_normalized_status *status=spx_status_resolve(&context,token);
        REQUIRE(status!=NULL);
        (void)printf("{id}|%s|%u",status->domain_id,(unsigned)status->code);
    }}
    (void)printf("|%u\n",(unsigned)(fixture_allocations-before));
    REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees);
}}
"#
        ));
        expected.push_str(&format!("{id}|{observation}|{allocations}\n"));
    }
    probe.push_str("return 0; }\n");
    let mut fixture = Fixture::new(SOURCE);
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), expected);
    }
    fixture.cleanup();
}

#[test]
fn operand_reads_in_wasm() {
    if !command_available("node") {
        return;
    }
    for (id, expected, _) in CASES {
        let name = id.strip_prefix("reads.").unwrap();
        // A record selects the aggregate lowering, which carries the String
        // runtime.
        let source = SOURCE.replace(
            "{ owned() }",
            &format!("{{ let marker = Marker {{ code: 0 }}; {name}() + marker.code }}"),
        )
            + "@id(\"reads.marker\") record Marker { @id(\"reads.marker.code\") code: i64, }\n";
        let ast = parse(&source, Path::new("operand-reads-web.spx")).unwrap();
        let diagnostics = verify::verify(&ast);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let fixture = Fixture::new(&source);
        let root = fixture.root.join("web");
        wasm::build_web(&ast, &root).unwrap();
        std::fs::write(
            root.join("probe.mjs"),
            r#"import {readFile} from 'node:fs/promises';
import {instantiateBytes,semanticStatus} from './semaprax.js';
const {instance}=await instantiateBytes(await readFile('./app.wasm'));
for(let i=0;i<40;i++) {
  let seen;
  try { seen=`ok|${instance.exports.semaprax_main()}`; }
  catch(error) { const status=semanticStatus(error); if(status===null) throw error; seen=`${status.domain_id}|${status.code}`; }
  if(i===39) process.stdout.write(seen);
}
"#,
        )
        .unwrap();
        let output = std::process::Command::new("node")
            .arg(root.join("probe.mjs"))
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{id}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(&String::from_utf8_lossy(&output.stdout), expected, "{id}");
        std::fs::remove_dir_all(&root).unwrap();
        fixture.cleanup();
    }
}

#[test]
fn native_string_search_matches_byte_offsets_for_owners_and_views() {
    let scalar = parse(
        "module demo;\n@id(\"app.main\") fn main() -> i64 { 0 }\n",
        Path::new("scalar.spx"),
    )
    .unwrap();
    assert!(!semaprax::codegen::emit_c(&scalar)
        .unwrap()
        .contains("spx_text_search_v1"));
    let generated = semaprax::codegen::emit_c(&program()).unwrap();
    assert_eq!(
        generated
            .matches("static uint64_t spx_text_search_v1(")
            .count(),
        1
    );
    if !command_available("clang") {
        return;
    }
    // Compare the actual emitted wrappers to an independent byte-by-byte
    // oracle at every start. Empty views can have no backing address.
    let probe = [
        include_str!("../native_owned_utf8_settlement_v1/allocations.c"),
        &generated,
        r#"
#undef malloc
#undef free

static int64_t naive(const char *text, size_t n, const char *needle, size_t m, size_t from) {
    for (size_t i = from; i <= n && m <= n - i; ++i) {
        size_t j = 0;
        while (j < m && text[i + j] == needle[j]) ++j;
        if (j == m) return (int64_t)i;
    }
    return -1;
}

static void check_pair(struct spx_context *ctx, const char *a, size_t n, const char *b, size_t m) {
    char *text = spx_string_from_literal(a, n), *needle = spx_string_from_literal(b, m);
    size_t before = fixture_allocations;
    bool expected = naive(a, n, b, m, 0) >= 0;
    REQUIRE(spx_string_contains(text, needle) == expected);
    REQUIRE(spx_text_contains_v1(a, n, b, m) == expected);
    for (size_t from = 0; from <= n; ++from) {
        int64_t out = INT64_MIN;
        REQUIRE(spx_string_find_v1(ctx, a, n, b, m, (int64_t)from, &out) == SPX_STATUS_SUCCESS);
        REQUIRE(out == naive(a, n, b, m, from));
    }
    REQUIRE(fixture_allocations == before);
    spx_string_drop(needle);
    spx_string_drop(text);
    REQUIRE(fixture_live == 0);
}

int main(void) {
    struct spx_status_entry entries[32];
    struct spx_context ctx = {0};
    REQUIRE(spx_context_init(&ctx, 19, entries, 32, NULL, NULL, NULL));
    char a[6], b[4];
    for (size_t n = 0; n <= sizeof a; ++n) {
        for (unsigned x = 0; x < (1u << n); ++x) {
            for (size_t i = 0; i < n; ++i) a[i] = (x >> i) & 1 ? 'a' : '\0';
            for (size_t m = 0; m <= sizeof b; ++m) {
                for (unsigned y = 0; y < (1u << m); ++y) {
                    for (size_t i = 0; i < m; ++i) b[i] = (y >> i) & 1 ? 'a' : '\0';
                    check_pair(&ctx, n ? a : NULL, n, m ? b : NULL, m);
                }
            }
        }
    }
    check_pair(&ctx, "\xc3\xa9\0\xc3\xa9\xc3\xaa", 7, "\xc3\xa9\xc3\xaa", 4);
    // Cross both fixed-width cutoffs. The oracle checks every byte start,
    // including the unaligned last candidate and searches inside a prefix.
    for (size_t width = 3; width <= 10; ++width) {
        const char pattern[] = "a\0bcdefghi";
        char span[24] = {0};
        memcpy(span, pattern, width);
        memcpy(span + width + 1, pattern, width);
        for (size_t i = 0; i < width; ++i) {
            span[i] ^= 1;
            check_pair(&ctx, span, 2 * width + 1, pattern, width);
            span[i] ^= 1;
        }
    }
    check_pair(&ctx, "aaaaaaaaaab", 11, "aaaaaaaaab", 10);
    check_pair(&ctx, "ababababababababab", 18, "babababab", 9);
    check_pair(&ctx, "aaaaaaaaaaaaaaaa", 16, "aaaaaaaab", 9);
    check_pair(&ctx, "babababababab", 13, "abababab", 8);
    check_pair(&ctx, "aaaaaaaaaaab", 12, "aaaaab", 6);
    check_pair(&ctx, "aaaaaaaaaaaa", 12, "aaaaab", 6);
    for (int64_t from = -1; from <= 4; from += 5) {
        int64_t out = INT64_MIN;
        spx_status_token token = spx_string_find_v1(&ctx, "abc", 3, NULL, 0, from, &out);
        const struct spx_normalized_status *status = spx_status_resolve(&ctx, token);
        REQUIRE(status && strcmp(status->domain_id, "semaprax.text.v1") == 0 && status->code == 1);
        REQUIRE(out == INT64_MIN);
    }
    return 0;
}
"#,
    ]
    .join("\n");
    let mut fixture = Fixture::new(SOURCE);
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), "");
    }
    fixture.cleanup();
}

#[test]
fn find_interval_hoists_only_immutable_outer_operands() {
    let source = include_str!("../../benchmarks/bend2-law-v1/fixtures/delimiter-v1/scan.spx");
    let emit = |text: &str| {
        let ast = parse(text, Path::new("scan.spx")).unwrap();
        let diagnostics = verify::verify(&ast);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        semaprax::codegen::emit_c(&ast).unwrap()
    };
    let fast = emit(source);
    assert!(fast.contains("spx_string_find_interval_v1(spx_ctx,"));
    for changed in [
        source.replace("let text = string_concat", "let mut text = string_concat"),
        source.replace("let delimiter =", "let mut delimiter ="),
        source
            .replace("    let delimiter = \"\\n\";\n", "")
            .replace(
                "        let found =",
                "        let delimiter = \"\\n\";\n        let found =",
            ),
    ] {
        let emitted = emit(&changed);
        assert!(!emitted.contains("spx_string_find_interval_v1(spx_ctx,"));
        assert!(emitted.contains("spx_string_find_v1(spx_ctx,"));
    }
    let outside = source.replace(
        "    let mut total = 0;",
        "    let outside = string_find(text, delimiter, 0);\n    let mut total = outside;",
    );
    let emitted = emit(&outside);
    assert!(emitted.contains("spx_string_find_interval_v1(spx_ctx,"));
    assert!(emitted.contains("spx_string_find_v1(spx_ctx,"));

    let nested = r#"module scan;

@id("scan.main")
fn main() -> i64 {
    let mut total = 0;
    let mut outer = 2;
    while outer > 0 {
        outer = outer - 1;
        let text = if outer == 1 { "bbx" } else { "aba" };
        let needle = "a";
        let mut i = 4;
        while i > 0 {
            let found = string_find(text, needle, { i = i - 1; i });
            total = total * 10 + found + 1;
        }
    }
    total
}
"#;
    let generated = emit(nested);
    assert_eq!(
        generated
            .matches("spx_string_find_interval_v1(spx_ctx,")
            .count(),
        1
    );
    let command = nested.replace(
        "module scan;",
        "module scan;\npermit { fs.read, process.args.read, process.stdout.write }",
    );
    let ast = parse(&command, Path::new("scan.spx")).unwrap();
    let resource =
        semaprax::codegen::emit_hir_c_with_source_resource_command(&hir::resolve(&ast).unwrap())
            .unwrap();
    assert!(!resource.contains("find_interval"));
    assert!(resource.contains("spx_string_find_v1(spx_ctx,"));
    let network = command.replace("fs.read", "network.http");
    let ast = parse(&network, Path::new("network.spx")).unwrap();
    let error =
        semaprax::codegen::emit_hir_c_with_source_resource_command(&hir::resolve(&ast).unwrap())
            .unwrap_err();
    assert_eq!(error.code, "SPX-T273");
    if !command_available("clang") {
        return;
    }
    let mut fixture = Fixture::new(nested);
    // Each entry into the inner loop must forget the prior text's miss.
    assert_eq!(
        fixture.native(&format!("#undef SPX_NO_ENTRY_WRAPPER\n{generated}"), "-O2"),
        "331\n"
    );
    let probe = [
        fast.as_str(),
        include_str!("../../benchmarks/bend2-law-v1/find_interval_probe.c"),
    ]
    .join("\n");
    assert_eq!(fixture.native(&probe, "-O2"), "62253 comparisons\n");
    fixture.cleanup();
}

#[test]
fn utf8_scalar_count_agrees_for_owners_and_unaligned_views() {
    let source = r#"module counters;

@id("counts.view")
fn count(text: borrow str) -> i64 { string_len_chars(text) }

@id("counts.main")
fn main() -> i64 {
    let text = "a\u{0}é日🙂e\u{301}";
    string_len_chars(text) * 100 + count(string_as_str(text))
}
"#;
    let ast = parse(source, Path::new("counts.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let generated = semaprax::codegen::emit_c(&ast).unwrap();
    assert_eq!(
        generated
            .matches("static uint64_t spx_utf8_count_v1(")
            .count(),
        1
    );
    assert!(generated.contains("spx_utf8_count_v1(value, spx_string_length_v10(value))"));
    assert!(generated.contains("spx_utf8_count_v1(value, length)"));
    if !command_available("clang") {
        return;
    }
    let mut fixture = Fixture::new(source);
    assert_eq!(
        fixture.native(&format!("#undef SPX_NO_ENTRY_WRAPPER\n{generated}"), "-O2"),
        "707\n"
    );
    let probe = [
        generated.as_str(),
        include_str!("../../benchmarks/bend2-law-v1/scalar_count_probe.c"),
    ]
    .join("\n");
    assert_eq!(fixture.native(&probe, "-O2"), "");
    fixture.cleanup();
}
