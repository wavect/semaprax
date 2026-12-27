//! Source-only controls. Deliberately use the source verifier directly.
use crate::ast::{BinaryOp, ExprKind, Program, Type};

fn parse(source: &str) -> Program {
    crate::parse(source, "width.spx").unwrap_or_else(|error| panic!("{source}: {error}"))
}

fn accepted(source: &str) -> Program {
    let program = parse(source);
    let diagnostics = super::verify(&program);
    assert!(
        !diagnostics.iter().any(|d| d.severity.is_error()),
        "{source}: {diagnostics:?}"
    );
    program
}

fn refused(program: &Program, code: &str) {
    let diagnostics = super::verify(program);
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == code && d.severity.is_error()),
        "expected {code} for {}: {diagnostics:?}",
        crate::format::canonical(program)
    );
}

#[test]
fn pinned_probes_keep_width_and_checked_addition_through_canonical_source() {
    for source in [
        include_str!("../../benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-success-v1.spx"),
        include_str!("../../benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-boundary-v2.spx"),
        include_str!("../../benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-overflow-v1.spx"),
    ] {
        let canonical = crate::format::canonical(&accepted(source));
        let replay = accepted(&canonical);
        assert_eq!(crate::format::canonical(&replay), canonical);
        let helper = replay.functions.iter().find(|f| f.name != "main").unwrap();
        assert_eq!(helper.return_type, Type::U32);
        if helper.name == "successor" {
            assert_eq!(helper.params[0].ty, Type::U32);
            assert_eq!((helper.requires.len(), helper.ensures.len()), (1, 1));
        }
        let mut ones = 0;
        helper.body.visit_all_nodes(&mut |node| {
            if matches!(node.kind, ExprKind::Uint32(1)) {
                ones += 1;
            }
        });
        assert_eq!(ones, 1);
        assert!(canonical.contains("4294967295u32"));
    }
}

fn main_source(body: &str) -> String {
    format!("module words; @id(\"words.main\") fn main() -> i64 {{ {body} }}")
}

#[test]
fn unsigned_order_and_typed_local_keep_the_high_bit_and_reject_changed_width() {
    let source = main_source(
        "let x: u32 = 0x8000_0000u32; let y: u32 = x + 1u32;
         if 0u32 < x && x <= y && y > x && y >= x && x != y && y == 2147483649u32 { 1 } else { 0 }",
    );
    let mut program = accepted(&source);
    let canonical = crate::format::canonical(&program);
    assert!(canonical.contains("2147483648u32"));
    assert_eq!(crate::format::canonical(&accepted(&canonical)), canonical);
    // A cached tree cannot relabel a same-magnitude usize as a u32 literal.
    let ExprKind::Block { statements, .. } = &mut program.functions[0].body.kind else {
        panic!("main block");
    };
    let crate::ast::Statement::Let { value, .. } = &mut statements[0] else {
        panic!("typed binding");
    };
    assert!(matches!(value.kind, ExprKind::Uint32(0x8000_0000)));
    value.kind = ExprKind::Usize(0x8000_0000);
    refused(&program, "SPX-T232");
}

#[test]
fn unsupported_operators_and_non_scalar_uses_fail_closed() {
    for expression in [
        "1u32 - 1u32",
        "1u32 * 1u32",
        "1u32 / 1u32",
        "1u32 % 1u32",
        "1u32 + 1",
        "1i32 + 1u32",
        "1u32 + 1u8",
        "1usize < 1u32",
    ] {
        refused(
            &parse(&main_source(&format!("let bad = {expression}; 0"))),
            "SPX-T208",
        );
    }
    for (body, code) in [
        ("let bad = -1u32; 0", "SPX-T206"),
        ("let bad = 1u32 == 1usize; 0", "SPX-T207"),
        ("let bad: u32 = 1; 0", "SPX-T232"),
        ("match 1u32 { _ => 0, }", "SPX-M103"),
    ] {
        refused(&parse(&main_source(body)), code);
    }
    for (source, code) in [
        (
            r#"@id("words.row") record Row { @id("words.row.x") x: u32, } fn main() -> i64 { 0 }"#,
            "SPX-T223",
        ),
        ("fn main() -> u32 { 0u32 }", "SPX-T104"),
        (
            "fn bad(x: Option<u32>) -> i64 { 0 } fn main() -> i64 { 0 }",
            "SPX-T223",
        ),
        (
            "fn bad(x: own Vec<u32>) -> i64 { 0 } fn main() -> i64 { 0 }",
            "SPX-T223",
        ),
        (
            "fn bad(x: borrow u32) -> i64 { 0 } fn main() -> i64 { 0 }",
            "SPX-O002",
        ),
    ] {
        refused(&parse(&format!("module words; {source}")), code);
    }
    for (body, code) in [
        ("match 1u32 { 1u32 => 1, _ => 0, }", "SPX-P206"),
        ("let x = 1u32 as i64; 0", "SPX-P106"),
        ("let x = 1 as u32; 0", "SPX-P106"),
    ] {
        assert_eq!(
            crate::parse(&main_source(body), "width.spx")
                .unwrap_err()
                .code,
            code
        );
    }
}

#[test]
fn type_binders_cannot_reinterpret_an_old_name_as_an_unsigned_scalar() {
    for declaration in [
        "record u32 { x: i64, } fn inspect(x: u32) -> i64 { x.x }",
        "variant u32 { Empty {} } fn inspect(x: u32) -> u32 { x }",
        "record Wrapper<u32> { x: u32, }",
        "fn identity<u32>(x: u32) -> u32 { x }",
    ] {
        let source = format!("module words; {declaration} fn main() -> i64 {{ 0 }}");
        let diagnostic = crate::parse(&source, "width.spx").unwrap_err();
        assert_eq!(diagnostic.code, "SPX-S113", "{source}: {diagnostic}");
        let span = diagnostic.span.unwrap();
        assert_eq!(&source[span.start..span.end], "u32");
    }
    let import = r#"module words;
        use type @id("other.row") from other as u32;
        fn identity(x: u32) -> u32 { x }
        fn main() -> i64 { 0 }"#;
    let diagnostic = crate::parse(import, "width.spx").unwrap_err();
    assert_eq!(diagnostic.code, "SPX-G170");
    let span = diagnostic.span.unwrap();
    assert_eq!(&import[span.start..span.end], "u32");
    let imported = parse(&import.replace("use type", "use function"));
    assert_eq!(imported.module_uses[0].alias, "u32");

    // The source verifier also checks declarations on a supplied AST.
    let mut renamed = accepted("module words; record Row { x: i64, } fn main() -> i64 { 0 }");
    renamed.types[0].name = "u32".into();
    refused(&renamed, "SPX-S113");
}

#[test]
fn value_names_stay_ordinary_without_any_unsigned_literal() {
    for declarations in [
        "fn u32(x: i64) -> i64 { x } fn main() -> i64 { u32(4) }",
        "fn f(u32: i64) -> i64 { u32 } fn main() -> i64 { f(5) }",
        "fn main() -> i64 { let u32 = 6; u32 }",
        "record Row { u32: i64, } fn get(row: Row) -> i64 { row.u32 } fn main() -> i64 { 0 }",
    ] {
        let program = accepted(&format!("module words; {declarations}"));
        let canonical = crate::format::canonical(&program);
        assert_eq!(crate::format::canonical(&accepted(&canonical)), canonical);
    }
}

#[test]
fn bound_u32_keeps_two_comparisons_in_separate_arguments() {
    for body in [
        "let x = 1; let u32 = 2; both(x < u32, u32 > (0))",
        "let x: u32 = 1u32; let u32: u32 = x + 1u32; both(x < u32, u32 > (0u32))",
    ] {
        let program = accepted(&format!(
            "module words;
             fn both(a: bool, b: bool) -> i64 {{ if a && b {{ 1 }} else {{ 0 }} }}
             fn main() -> i64 {{ {body} }}"
        ));
        let canonical = crate::format::canonical(&program);
        let replay = accepted(&canonical);
        assert_eq!(crate::format::canonical(&replay), canonical);
        for source in [&program, &replay] {
            let ExprKind::Block { tail, .. } = &source.functions[1].body.kind else {
                panic!("main block");
            };
            let ExprKind::Call { name, args, .. } = &tail.kind else {
                panic!("call to both");
            };
            assert_eq!(name, "both");
            assert_eq!(args.len(), 2);
            for (arg, expected) in args.iter().zip([BinaryOp::Lt, BinaryOp::Gt]) {
                assert!(matches!(arg.kind, ExprKind::Binary { op, .. } if op == expected));
            }
        }
    }
}

#[test]
fn unsigned_word_stays_out_of_public_scalar_signatures_and_aggregate_payloads() {
    use crate::abi_report::scalar_export::admission;

    let source = accepted(
        r#"module words;
@id("words.take") fn take(n: u32) -> i64 { if n > 0u32 { 1 } else { 0 } }
@id("words.give") fn give() -> u32 { 1u32 }
@id("words.main") fn main() -> i64 { take(give()) }
"#,
    );
    let status = |name: &str| admission(source.functions.iter().find(|f| f.name == name).unwrap());
    assert_eq!(status("take"), Some("unsupported_parameter_type"));
    assert_eq!(status("give"), Some("unsupported_result_type"));
    assert_eq!(status("main"), None);

    for ty in ["Map<u32, i64>", "Map<i64, u32>"] {
        let map =
            format!("module words; fn bad(m: borrow {ty}) -> i64 {{ 0 }} fn main() -> i64 {{ 0 }}");
        assert_eq!(
            crate::parse(&map, "width.spx").unwrap_err().code,
            "SPX-T274"
        );
    }
    for (declaration, code) in [
        (
            r#"@id("words.item") class Item { @id("words.item.x") x: u32, }"#,
            "SPX-T223",
        ),
        (
            r#"@id("words.choice") variant Choice {
            @id("words.choice.a") A { @id("words.choice.a.x") x: u32, },
        }"#,
            "SPX-T215",
        ),
        ("fn bad(m: borrow Set<u32>) -> i64 { 0 }", "SPX-T223"),
        ("fn bad(m: Result<i64, u32>) -> i64 { 0 }", "SPX-T223"),
    ] {
        refused(
            &parse(&format!(
                "module words; {declaration} fn main() -> i64 {{ 0 }}"
            )),
            code,
        );
    }
}
