//! Direct borrowed text byte access uses the existing total byte-read contract.
use semaprax::{format, graph, hir, parse, verify, wasm};
use std::path::Path;

pub(super) const DIRECT: &str = r#"module test.borrowed_byte_widening;

@id("byte.read")
fn read(text: borrow str, index: usize) -> i64
{
    match str_byte_at(text, index) { Option::Some { value: byte } => i64_from_u8(byte), Option::None {} => -1, }
}

@id("byte.scan")
fn scan(text: borrow str) -> i64
{
    let mut index = 0usize;
    let mut total = 0;
    while index < 4usize {
        total = total + match str_byte_at(text, index) { Option::Some { value: byte } => i64_from_u8(byte), Option::None {} => 0, };
        index = index + 1usize;
        0
    }
    total
}

@id("app.main")
fn main() -> i64
{
    let text = "é\u{0}";
    let raw = string_as_str(text);
    let empty = "";
    let raw_empty = string_as_str(empty);
    if scan(raw) == 364 && scan(raw_empty) == 0 {
    read(raw, 0usize) + read(raw, 1usize) + read(raw, 2usize) + read(raw, 3usize) + read(raw, 4294967296usize) + read(raw, 18446744073709551615usize) + read(raw_empty, 0usize)
    } else {
        -1
    }
}
"#;

#[test]
fn borrowed_text_byte_at_graph_signature_and_cleanup_are_exact() {
    let ast = parse(DIRECT, Path::new("direct-byte-read.spx")).unwrap();
    assert!(verify::verify(&ast).is_empty());
    let text = format::canonical(&ast);
    let reparsed = parse(&text, Path::new("canonical.spx")).unwrap();
    assert_eq!(
        graph::to_json(&ast).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    assert!(graph::to_json(&ast)
        .unwrap()
        .contains("\"callee\":\"core.str.byte-at\""));
    let program = hir::resolve(&ast).unwrap();
    hir::validate(&program).unwrap();
    let read = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == "byte.read")
        .unwrap();
    assert!(
        read.cleanup_plan.slots.is_empty(),
        "read borrows its input and yields Copy data"
    );
    // An inferred unused result must select its Option layout and byte runtime,
    // without a source-authored Option type, pattern, or explicit byte view.
    let inferred = parse("module t; @id(\"t.read\") fn inspect(text:borrow str,index:usize)->i64 { let ignored=str_byte_at(text,index); 0 } @id(\"app.main\") fn main()->i64 { 0 }", Path::new("inferred.spx")).unwrap();
    hir::validate(&hir::resolve(&inferred).unwrap()).unwrap();
    wasm::emit_module(&inferred).unwrap();
    // Frozen public text signatures/call shapes stay closed to Option<u8>.
    assert_eq!(
        wasm::emit_module_with_text_exports(&ast, &["byte.read".to_owned()])
            .unwrap_err()
            .code,
        "SPX-W119"
    );
}

#[test]
fn borrowed_text_byte_at_preserves_source_and_hir_refusals() {
    for (body, code) in [
        ("str_byte_at(text, str_len_bytes(text))", "SPX-T205"),
        ("str_byte_at(text)", "SPX-T204"),
        ("str_byte_at(\"owned\", 0usize)", "SPX-T205"),
        ("str_byte_at<u8>(text, 0usize)", "SPX-T225"),
    ] {
        let source=format!("module t; @id(\"t.read\") fn read(text:borrow str)->i64 {{ let ignored = {body}; 0 }} @id(\"app.main\") fn main()->i64 {{ 0 }}");
        let ast = parse(&source, Path::new("invalid.spx")).unwrap();
        assert!(verify::verify(&ast)
            .iter()
            .any(|diagnostic| diagnostic.code == code));
        assert!(hir::resolve(&ast)
            .unwrap_err()
            .iter()
            .any(|diagnostic| diagnostic.code == code));
    }
    let ast=parse("module t; @id(\"t.read\") fn str_byte_at(text:borrow str,index:usize)->i64 { 0 } @id(\"app.main\") fn main()->i64 { 0 }", Path::new("reserved.spx")).unwrap();
    assert!(verify::verify(&ast)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-S113"));
    let source="module t; @id(\"t.read\") fn read(text:borrow str,index:usize)->i64 { let ignored = str_byte_at(text,index); 0 } @id(\"app.main\") fn main()->i64 { 0 }";
    let ast = parse(source, Path::new("hostile.spx")).unwrap();
    for forged in 0..3 {
        let mut program = hir::resolve(&ast).unwrap();
        let read = program
            .functions
            .iter_mut()
            .find(|function| function.id.as_str() == "t.read")
            .unwrap();
        let hir::ResolvedExprKind::Block { statements, .. } = &mut read.body.kind else {
            panic!("block")
        };
        let hir::ResolvedStatement::Let { value, .. } = &mut statements[0] else {
            panic!("read result binding")
        };
        let hir::ResolvedExprKind::Call {
            args,
            type_arguments,
            ..
        } = &mut value.kind
        else {
            panic!("call")
        };
        match forged {
            0 => args[0].ownership = hir::OwnershipMode::Own,
            1 => args[1].ty = hir::ResolvedType::I64,
            _ => type_arguments.push(hir::ResolvedType::U8),
        }
        assert_eq!(hir::validate(&program).unwrap_err().code, "SPX-H006");
    }
}

#[test]
fn borrowed_text_byte_at_loop_index_is_checked() {
    let source="module t; @id(\"t.scan\") fn scan(text:borrow str)->i64 { let mut index=0usize; let mut total=0; while index<3usize { total=total+match str_byte_at(text,index) { Option::Some { value:byte }=>i64_from_u8(byte), Option::None {}=>0, }; index=index+1usize; 0 } total } @id(\"app.main\") fn main()->i64 { 0 }";
    let ast = parse(source, Path::new("loop.spx")).unwrap();
    assert!(verify::verify(&ast).is_empty());
    hir::validate(&hir::resolve(&ast).unwrap()).unwrap();
    wasm::emit_module(&ast).unwrap();
    let invalid = source.replace(
        "str_byte_at(text,index)",
        "str_byte_at(text,string_len(\"allocation\"))",
    );
    let ast = parse(&invalid, Path::new("invalid-loop.spx")).unwrap();
    assert!(verify::verify(&ast)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T205"));
}

#[test]
fn native_byte_reads_reuse_only_direct_immutable_checked_views() {
    use super::owned_string_loops_v1::support::Fixture;
    if !super::byte_widening::available("clang") {
        return;
    }
    let mutable = parse("module checked.mutable; @id(\"app.main\") fn main()->i64 { let text=\"é\"; let mut raw=string_as_str(text); 0 }", Path::new("mutable.spx")).unwrap();
    assert!(verify::verify(&mutable)
        .iter()
        .any(|d| d.code == "SPX-T264"));
    assert!(hir::resolve(&mutable)
        .unwrap_err()
        .iter()
        .any(|d| d.code == "SPX-T264"));
    let read = "match str_byte_at(raw, 0usize) { Option::Some { value: byte } => i64_from_u8(byte), Option::None {} => -1, }";
    for (label, setup, body, expected_checks, expected_value) in [
        ("direct", "let raw = string_as_str(text);".to_owned(), format!("let mut i = 0usize; let mut total = 0; while i < 100usize {{ total = total + {read}; i = i + 1usize; 0 }} total"), 2, 19500),
        ("alias", "let original = string_as_str(text); let raw = original;".to_owned(), format!("let first = {read}; first + {read}"), 4, 390),
    ] {
        let source = format!("module checked.byte; @id(\"app.main\") fn main()->i64 {{ let text = \"é\\u{{0}}\"; {setup} {body} }}");
        let ast = parse(&source, Path::new(label)).unwrap();
        assert!(verify::verify(&ast).is_empty(), "{label}: {:?}", verify::verify(&ast));
        let c = semaprax::codegen::emit_c(&ast).unwrap();
        let signature = "static __attribute__((unused)) void spx_str_require_valid(spx_str_v1 value) {";
        assert_eq!(c.matches(signature).count(), 1);
        // Observe the complete validator; its original body remains unchanged.
        let c = c.replacen(signature, &format!("static unsigned validation_calls;\n{signature}\n    ++validation_calls;"), 1);
        let probe = format!("{}\n#define REQUIRE(c) do {{ if (!(c)) return 91; }} while (0)\n{c}\nint main(void) {{ REQUIRE(fixture_binary_stdout()); struct spx_status_entry entries[32]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL)); int64_t value=-1; REQUIRE(spx_decl_6170702e6d61696e(&context,&value)==0); REQUIRE(value==INT64_C({expected_value})); REQUIRE(validation_calls=={expected_checks}); return 0; }}", include_str!("../support/native_fixture_stdio.c"));
        let mut fixture = Fixture::new(&source);
        for optimization in ["-O0", "-O2"] {
            assert_eq!(fixture.native(&probe, optimization), "", "{label}");
        }
        fixture.cleanup();
    }
}

#[test]
fn native_byte_reads_preserve_foreign_utf8_validation_at_every_read() {
    use super::owned_string_loops_v1::support::Fixture;
    use std::process::Command;
    if !super::byte_widening::available("clang") {
        return;
    }
    let ast = parse(DIRECT, Path::new("foreign-byte-read.spx")).unwrap();
    let c = semaprax::codegen::emit_c(&ast).unwrap();
    let symbol = crate::native_names::declaration("byte.read");
    // Exercise the ordinary, unmodified generated validator on foreign views.
    for (label, bytes, len, index, success) in [
        ("valid-first", "0xc3,0xa9,0", "3", "0", true),
        ("valid-nul", "0xc3,0xa9,0", "3", "2", true),
        ("empty", "0", "0", "UINT64_MAX", true),
        ("overlong", "0xc0,0x80", "2", "0", false),
        ("truncated", "0xe2,0x82", "2", "0", false),
        ("surrogate", "0xed,0xa0,0x80", "3", "0", false),
        ("bad-continuation", "0xe2,0x28,0xa1", "3", "0", false),
        (
            "invalid-even-out-of-bounds",
            "0xff",
            "1",
            "UINT64_MAX",
            false,
        ),
        // The validator takes ASCII eight bytes at a time from the start.
        (
            "ascii-run",
            "97,97,97,97,97,97,97,97,0xc3,0xa9",
            "10",
            "10",
            true,
        ),
        (
            "invalid-last-of-run",
            "97,97,97,97,97,97,97,0xff",
            "8",
            "0",
            false,
        ),
        (
            "truncated-after-run",
            "97,97,97,97,97,97,97,97,0xc3",
            "9",
            "0",
            false,
        ),
        ("null-nonempty", "0", "1", "0", false),
    ] {
        let data = if label == "null-nonempty" {
            "NULL"
        } else {
            "bytes"
        };
        let expected = if label == "valid-first" {
            195
        } else if label == "valid-nul" {
            0
        } else {
            -1
        };
        let result_check = if success {
            format!("REQUIRE(status==0); REQUIRE(value==INT64_C({expected}));")
        } else {
            "(void)status;".to_owned()
        };
        let probe = format!("{}\n#define REQUIRE(c) do {{ if (!(c)) return 91; }} while (0)\n{c}\nint main(void) {{ REQUIRE(fixture_binary_stdout()); struct spx_status_entry entries[32]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL)); const uint8_t bytes[]={{ {bytes} }}; (void)bytes; int64_t value=-9; int status={symbol}(&context,(spx_str_v1){{{data},{len}}},{index},&value); {result_check} return 0; }}", include_str!("../support/native_fixture_stdio.c"));
        let mut fixture = Fixture::new(DIRECT);
        let source = fixture.write("probe.c", probe);
        for optimization in ["-O0", "-O2"] {
            let name = format!(
                "foreign-{label}{optimization}{}",
                std::env::consts::EXE_SUFFIX
            );
            let exe = fixture.write(&name, "");
            if cfg!(windows) {
                for extension in ["lib", "exp", "pdb", "ilk"] {
                    fixture.write(&format!("foreign-{label}{optimization}.{extension}"), "");
                }
            }
            let compile = Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
                .args([
                    "-std=c11",
                    optimization,
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-DSPX_NO_ENTRY_WRAPPER",
                ])
                .arg(&source)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(
                compile.status.success(),
                "{label}: {}",
                String::from_utf8_lossy(&compile.stderr)
            );
            #[cfg(unix)]
            let result = Command::new("sh")
                .args(["-c", "ulimit -c 0; exec \"$@\"", "spx-byte-read-test"])
                .arg(&exe)
                .output()
                .unwrap();
            #[cfg(not(unix))]
            let result = Command::new(&exe).output().unwrap();
            assert_eq!(
                result.status.success(),
                success,
                "{label} {optimization}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            if !success {
                assert!(
                    String::from_utf8_lossy(&result.stderr).contains("borrowed str"),
                    "{label}: {:?}",
                    result
                );
            }
        }
        fixture.cleanup();
    }
}

const PARAMETER_READS: &str = r#"module checked.parameter;

@id("text.total")
fn total(text: borrow str) -> i64
{
    let mut index = 0usize;
    let mut sum = 0;
    while i64_from_usize(index) < str_len_bytes(text) {
        sum = sum + match str_byte_at(text, index) { Option::Some { value: byte } => i64_from_u8(byte), Option::None {} => 0, };
        index = index + 1usize;
        0
    }
    let bytes = str_as_bytes(text);
    for byte in bytes { sum = sum + i64_from_u8(byte); }
    if str_is_empty(text) { -1 } else { sum }
}

@id("text.length")
fn length(text: borrow str) -> i64
{
    str_len_bytes(text)
}

@id("text.empty")
fn empty(text: borrow str) -> bool
{
    str_is_empty(text)
}

@id("text.view")
fn view(text: borrow str) -> usize
{
    let bytes = str_as_bytes(text);
    byte_len(bytes)
}

@id("app.main")
fn main() -> i64
{
    let owner = "a\u{0}é";
    let none = "";
    let text = string_as_str(owner);
    let blank = string_as_str(none);
    total(text) * 10 + total(blank)
}
"#;

#[test]
fn native_parameter_reads_validate_each_view_once() {
    use super::owned_string_loops_v1::support::Fixture;
    let expected = 2 * (97 + 195 + 169) * 10 - 1;
    let interpreted = crate::probes::interpret_main(PARAMETER_READS, "parameter-reads");
    assert_eq!(
        interpreted["payload"]["outcome"]["value"],
        expected.to_string(),
        "{interpreted}"
    );
    if !super::byte_widening::available("clang") {
        return;
    }
    let ast = parse(PARAMETER_READS, Path::new("parameter.spx")).unwrap();
    let c = semaprax::codegen::emit_c(&ast).unwrap();
    let signature = "static __attribute__((unused)) void spx_str_require_valid(spx_str_v1 value) {";
    assert_eq!(c.matches(signature).count(), 1);
    let counted = c.replacen(
        signature,
        &format!("static unsigned validation_calls;\n{signature}\n    ++validation_calls;"),
        1,
    );
    let start = format!("{}\n#define REQUIRE(c) do {{ if (!(c)) return 91; }} while (0)\n{counted}\nint main(void) {{ REQUIRE(fixture_binary_stdout()); struct spx_status_entry entries[32]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));", include_str!("../support/native_fixture_stdio.c"));
    let main = crate::native_names::declaration("app.main");
    // Two views, each checked twice where it is produced and never again.
    let probe = format!("{start} int64_t value=0; REQUIRE({main}(&context,&value)==0); REQUIRE(value==INT64_C({expected})); REQUIRE(validation_calls==4); return 0; }}");
    let mut fixture = Fixture::new(PARAMETER_READS);
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), "");
    }
    fixture.cleanup();
    // A view the host supplies is still checked before the first statement,
    // for every operation that no longer repeats the check.
    for (id, ty) in [
        ("text.total", "int64_t"),
        ("text.length", "int64_t"),
        ("text.empty", "bool"),
        ("text.view", "uint64_t"),
    ] {
        let symbol = crate::native_names::declaration(id);
        for (bytes, accepted) in [("0xc3,0xa9", true), ("0xc3,0x28", false)] {
            let probe = format!("int main(void) {{ struct spx_status_entry entries[32]; struct spx_context context={{0}}; if (!spx_context_init(&context,19,entries,32,NULL,NULL,NULL)) return 91; const uint8_t bytes[]={{ {bytes} }}; {ty} value={{0}}; return (int){symbol}(&context,(spx_str_v1){{bytes,2}},&value); }}");
            crate::native_probe::with_native_probe(&c, &probe, id, |executable, optimization| {
                let result = std::process::Command::new(executable).output().unwrap();
                assert_eq!(result.status.success(), accepted, "{id} {optimization}");
                if !accepted {
                    assert!(String::from_utf8_lossy(&result.stderr)
                        .contains("borrowed str is not canonical UTF-8"));
                }
            });
        }
    }
}

#[test]
fn native_keyword_comparisons_reuse_checked_operands_but_validate_foreign_views() {
    let source = r#"module checked.keyword;
@id("keyword.kind")
fn kind(name: borrow str) -> i64 {
    match name {
        "checkout01" => 1, "checkout02" => 2, "checkout03" => 3, "checkout04" => 4,
        "checkout05" => 5, "checkout06" => 6, "checkout07" => 7, "checkout08" => 8,
        _ => str_len_bytes(name),
    }
}
@id("keyword.pair")
fn pair(a: borrow str, b: borrow str) -> bool {
    let same = a == b;
    let different = b != a;
    same && !different
}
@id("keyword.order")
fn ordered(a: borrow str, b: borrow str) -> i64 {
    let lt = if a < b { 1 } else { 0 };
    let le = if a <= b { 2 } else { 0 };
    let gt = if a > b { 4 } else { 0 };
    let ge = if a >= b { 8 } else { 0 };
    lt + le + gt + ge
}
@id("keyword.mixed")
fn mixed() -> i64 {
    let owner = "é\u{0}x";
    let view = string_as_str(owner);
    let alias = view;
    let skipped = false && view < str"missing";
    if alias <= view && view >= alias && str"é" < view && view > str"" && !skipped { 42 } else { 0 }
}
@id("app.main")
fn main() -> i64 {
    let owner = "é\u{0}x";
    let view = string_as_str(owner);
    let alias = view;
    if view == alias && alias == view { 42 } else { 0 }
}
"#;
    let interpreted = crate::probes::interpret_main(source, "keyword-comparisons");
    assert_eq!(interpreted["payload"]["outcome"]["value"], "42");
    if !super::byte_widening::available("clang") {
        return;
    }
    let ast = parse(source, Path::new("keyword.spx")).unwrap();
    let c = semaprax::codegen::emit_c(&ast).unwrap();
    // Count complete checks by backing identity, including distinct equal-length
    // inputs. The validator and the call-depth-zero entry guards stay intact.
    let signature = "static __attribute__((unused)) void spx_str_require_valid(spx_str_v1 value) {";
    assert_eq!(c.matches(signature).count(), 1);
    let counted = c.replacen(signature, &format!(
        "static const uint8_t *watched;\nstatic unsigned input_checks, other_checks;\n{signature}\n    if (value.data == watched) ++input_checks; else ++other_checks;"
    ), 1);
    let probe = r#"
#include <stdio.h>
#define CHECK(test) do { if (!(test)) return __LINE__ % 200 + 1; } while (0)
static void report(const char *label) {
    printf("%s %u %u\n", label, input_checks, other_checks);
    input_checks = other_checks = 0;
}
int main(int argc, char **argv) {
    struct spx_status_entry entries[32];
    struct spx_context ctx = {0};
    CHECK(spx_context_init(&ctx, 19, entries, 32, NULL, NULL, NULL));
    int64_t value = -1;
    bool same = false;
    const uint8_t first[] = "checkout01", last[] = "checkout08";
    const uint8_t missing[4096] = {0};
    const uint8_t a[] = {0xc3, 0xa9, 0, 'x'}, b[] = {0xc3, 0xa9, 0, 'x'};
    const spx_str_v1 left = {a, sizeof a}, right = {b, sizeof b};
    if (argc > 1) {
        const uint8_t malformed[4096] = {[4095] = 0xff};
        const spx_str_v1 bad = {malformed, sizeof malformed};
        if (argv[1][0] == 'k') return (int)KIND(&ctx, bad, &value);
        if (argv[1][0] == 'a') return (int)ORDER(&ctx, bad, right, &value);
        if (argv[1][0] == 'b') return (int)ORDER(&ctx, left, bad, &value);
        if (argv[1][0] == 'l') return (int)PAIR(&ctx, bad, right, &same);
        return (int)PAIR(&ctx, left, bad, &same);
    }
    watched = first;
    CHECK(KIND(&ctx, ((spx_str_v1){first, 10}), &value) == 0 && value == 1);
    report("first");
    watched = last;
    CHECK(KIND(&ctx, ((spx_str_v1){last, 10}), &value) == 0 && value == 8);
    report("last");
    watched = missing;
    CHECK(KIND(&ctx, ((spx_str_v1){missing, sizeof missing}), &value) == 0 && value == 4096);
    report("default");
    watched = a;
    CHECK(PAIR(&ctx, left, right, &same) == 0 && same);
    report("pair");
    watched = NULL;
    CHECK(ENTRY(&ctx, &value) == 0 && value == 42);
    report("alias");
    const uint8_t prefix[] = {0xc3, 0xa9}, later[] = {0xc3, 0xa9, 0, 'y'}, ascii[] = {0x7f};
    watched = a;
    CHECK(ORDER(&ctx, left, right, &value) == 0 && value == 10);
    report("equal");
    CHECK(ORDER(&ctx, left, ((spx_str_v1){prefix, sizeof prefix}), &value) == 0 && value == 12);
    report("prefix");
    CHECK(ORDER(&ctx, left, ((spx_str_v1){later, sizeof later}), &value) == 0 && value == 3);
    report("after-nul");
    CHECK(ORDER(&ctx, ((spx_str_v1){ascii, 1}), left, &value) == 0 && value == 3);
    report("unsigned");
    CHECK(ORDER(&ctx, ((spx_str_v1){NULL, 0}), left, &value) == 0 && value == 3);
    report("empty");
    watched = NULL;
    CHECK(MIXED(&ctx, &value) == 0 && value == 42);
    report("mixed");
    return 0;
}
"#
    .replace("KIND", &crate::native_names::declaration("keyword.kind"))
    .replace("PAIR", &crate::native_names::declaration("keyword.pair"))
    .replace("ORDER", &crate::native_names::declaration("keyword.order"))
    .replace("MIXED", &crate::native_names::declaration("keyword.mixed"))
    .replace("ENTRY", &crate::native_names::declaration("app.main"));
    crate::native_probe::with_native_probe(&counted, &probe, "keywords", |executable, level| {
        let run = std::process::Command::new(executable).output().unwrap();
        assert!(run.status.success(), "{level}: {run:?}");
        let report = String::from_utf8(run.stdout).unwrap();
        println!("OPT3360 OPT3364 {level} input_checks other_checks\n{report}");
        // Every attempted literal still has a check. The local constructor has
        // two checks and the alias needs another at each comparison.
        assert_eq!(
            report.lines().collect::<Vec<_>>(),
            [
                "first 1 1",
                "last 1 8",
                "default 1 8",
                "pair 1 1",
                "alias 0 4",
                "equal 1 1",
                "prefix 1 1",
                "after-nul 1 1",
                "unsigned 1 1",
                "empty 1 1",
                // Two producer checks, two aliases, two literals. The lazy
                // operand must add no check for its literal.
                "mixed 0 6"
            ]
        );
        for operand in ["keyword", "left", "right", "a-order", "b-order"] {
            let run = std::process::Command::new(executable)
                .arg(operand)
                .output()
                .unwrap();
            assert!(!run.status.success(), "{level} {operand}");
            assert!(
                String::from_utf8_lossy(&run.stderr)
                    .contains("borrowed str is not canonical UTF-8"),
                "{level} {operand}: {run:?}"
            );
        }
    });
}
