//! `&`, `|`, `^`, `<<`, `>>` and `~` spell the checked `i64` functions.
use super::{checked_program, parity_cases, parse};
use semaprax::{format, graph};

const SOURCE: &str = r#"module test.bit_operators;
const MASK: i64 = 1 << 4 | 3;
@id("bit.precedence") fn precedence() -> i64 {
    let a = 12;
    let b = 10;
    let c = 5;
    let order = a | b ^ c & 6 == 14 && a & b == 8 && 1 + 1 << 2 + 1 == 16 && 1 | 2 << 1 == 5 && a ^ b < 7;
    let grouped = (a | b) & 3 == 2 && a - (b & 3) == 10 && 256 >> 2 >> 1 == 32 && 1 << 2 << 3 == 32;
    let tight = ~a & 15 == 3 && -a & 15 == 4 && ~-a == 11 && -~a == 13 && !(~a == 12) && ~~a == a;
    let cast = 200u8 as i64 & 15 == 8 && (a & 4) as f64 == 4.0;
    if order && grouped && tight && cast { 0 } else { 1 }
}
@id("bit.tokens") fn tokens() -> i64 {
    let a = 40;
    let n = 2;
    let arm = match n { 1 | 2 => n | 4, _ => 0, };
    let shifted = a << n >> (n) == a && a < a << n && a >> n < a && a > a >> n;
    if shifted && MASK == 19 && MASK & 1 == 1 { arm } else { 0 }
}
@id("bit.compound") fn compound() -> i64 {
    let mut x = 255;
    x &= 60;
    x |= 1 + 2;
    x ^= 5;
    x <<= 1 + 1;
    x >>= 1;
    x
}
@id("bit.contract") fn contract(value: i64) -> i64
    requires value & 7 == 0
    ensures result << 3 == value
{ return value >> 3; }
@id("bit.contracted") fn contracted() -> i64 { contract(-64) }
@id("bit.complement") fn complement() -> i64 { return ~5; }
@id("bit.shl64") fn shl64() -> i64 { 1 << 64 }
@id("bit.shr_negative") fn shr_negative() -> i64 { 1 >> -1 }
@id("bit.compound64") fn compound64() -> i64 { let mut x = 1; x <<= 64; x }
@id("bit.count_first") fn count_first() -> i64 { 1 << 64 | 1 / 0 }
@id("bit.left_first") fn left_first() -> i64 { 1 / 0 << 64 }
@id("bit.right_before_check") fn right_before_check() -> i64 { 1 << 1 / 0 }
@id("bit.lazy") fn lazy() -> i64 { if false && 1 << 64 == 0 { 1 } else { 0 } }
@id("app.main") fn main() -> i64 { precedence() }
"#;

const OUT_OF_RANGE: &str = "semaprax.convert.v1|1";
const DIVISION: &str = "semaprax.arithmetic.v1|4";
const CASES: &[(&str, &str)] = &[
    ("bit.precedence", "ok|0"),
    ("bit.tokens", "ok|6"),
    // 60, 63, 58, 232, 116
    ("bit.compound", "ok|116"),
    ("bit.contracted", "ok|-8"),
    ("bit.complement", "ok|-6"),
    ("bit.shl64", OUT_OF_RANGE),
    ("bit.shr_negative", OUT_OF_RANGE),
    ("bit.compound64", OUT_OF_RANGE),
    ("bit.count_first", OUT_OF_RANGE),
    ("bit.left_first", DIVISION),
    ("bit.right_before_check", DIVISION),
    ("bit.lazy", "ok|0"),
];

fn main_body(body: &str) -> String {
    format!("module test.bits;\n@id(\"bits.pair\") record Pair {{ @id(\"bits.pair.flags\") flags: i64, @id(\"bits.pair.byte\") byte: u8, }}\n@id(\"app.main\") fn main() -> i64 {{ {body} }}\n")
}

#[test]
fn bit_operators_agree_on_all_backends() {
    parity_cases(SOURCE, CASES, false);
}

#[test]
fn bit_operators_print_the_functions_and_keep_the_graph() {
    let sugar = checked_program(SOURCE);
    let canonical = format::canonical(&sugar);
    for explicit in [
        "i64_bit_or(a, i64_bit_xor(b, i64_bit_and(c, 6))) == 14",
        "i64_bit_and(a, b) == 8",
        "i64_shl(1 + 1, 2 + 1) == 16",
        "i64_bit_or(1, i64_shl(2, 1)) == 5",
        "i64_bit_xor(a, b) < 7",
        "i64_shr(i64_shr(256, 2), 1)",
        "i64_bit_and(i64_bit_not(a), 15)",
        "i64_shr(i64_shl(a, n), n)",
        "x = i64_bit_or(x, 1 + 2);",
        "x = i64_shl(x, 1 + 1);",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    let explicit = checked_program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

#[test]
fn bit_operators_need_certain_i64_operands() {
    let unknown = "let m = match 1 { 1 => 1, _ => 2, };";
    for (body, message, help) in [
        ("1u8 & 2u8; 0", "`&` is not defined for `u8`", "a as i64"),
        ("1usize << 2; 0", "for `usize`", "i64_shl(a, count)"),
        ("1 << 2usize", "for `usize`", "i64_shl(a, count)"),
        ("1i32 ^ 2i32; 0", "for `i32`", "i64_bit_xor(a, b)"),
        ("1.0 | 2.0; 0", "for `f64`", "i64_bit_or(a, b)"),
        ("let s = \"a\"; s & 1", "for `string`", "i64_bit_and"),
        ("true & (1 == 1); 0", "for `bool`", "`&&`"),
        ("1 == 1 | true; 0", "for `bool`", "`||`"),
        ("(1 < 2) ^ true; 0", "for `bool`", "a != b"),
        ("~true; 0", "`~` is not defined for `bool`", "`!`"),
        ("~1u8; 0", "for `u8`", "i64_bit_not(a)"),
        (
            &format!("{unknown} m & m"),
            "is not declared here",
            "i64_bit_and(a, b)",
        ),
        (
            &format!("{unknown} m >> 1"),
            "is not declared here",
            "i64_shr(a, count)",
        ),
        (
            &format!("{unknown} ~m"),
            "is not declared here",
            "i64_bit_not(a)",
        ),
        ("8 >>> 1", "expected an expression", "i64_ushr"),
    ] {
        let error = parse(&main_body(body), "bits.spx").expect_err(body);
        assert!(error.message.contains(message), "{body}: {error}");
        assert!(
            error.help.as_deref().unwrap().contains(help),
            "{body}: {error}"
        );
    }
    // Field types are known at parse time. An explicit intrinsic still checks its arguments.
    let field = "let p = Pair { flags: 6, byte: 1u8, };";
    checked_program(&main_body(&format!("{field} p.flags & 3")));
    let error = parse(&main_body(&format!("{field} p.byte & 3")), "bits.spx").unwrap_err();
    assert_eq!(error.code, "SPX-P106");
    assert!(error.message.contains("`&` is not defined for `u8`"));
    let program = parse(
        &main_body(&format!("{field} i64_bit_and(p.byte, 3)")),
        "bits.spx",
    )
    .unwrap();
    assert!(semaprax::verify::verify(&program)
        .iter()
        .any(|error| error.code == "SPX-T205"));
}

/// Type arguments, or-patterns and closure bars keep their tokens.
#[test]
fn neighbouring_tokens_keep_their_meaning() {
    let source = r#"module test.bits;
@id("bits.apply") fn apply(f: fn(i64) -> i64, value: i64) -> i64 { f(value) }
@id("app.main") fn main() -> i64 {
    let nested: Vec<Vec<i64>> = vec_with_capacity<Vec<i64>>(1usize);
    let arm: i64 = match 2 { 1 | 2 => 1 | 2, _ => 0, };
    apply(|x| x | 1, arm << 1 >> (arm))
}
"#;
    let program = parse(source, "bits.spx").unwrap();
    let canonical = format::canonical(&program);
    for kept in [
        "let nested: Vec<Vec<i64>> = vec_with_capacity<Vec<i64>>(1usize);",
        "1 | 2 => i64_bit_or(1, 2),",
        "i64_bit_or(x, 1)",
        "i64_shr(i64_shl(arm, 1), arm)",
    ] {
        assert!(canonical.contains(kept), "{kept}\n{canonical}");
    }
    let errors = semaprax::verify::verify(&program);
    let closure = errors.iter().find(|error| error.code == "SPX-T288");
    let help = closure.and_then(|error| error.help.as_deref()).unwrap();
    assert!(help.contains("calls `i64_bit_or`"), "{help}");
}

/// `&x` and `&T` are borrow habits, not operators.
#[test]
fn a_prefix_ampersand_keeps_its_refusal() {
    for body in [
        "let x = 1; let y = &x; y",
        "let x = 1; main(&x)",
        "let x = 1; let y = &mut x; 0",
        "let x = 1; x & &x",
        "let x = 1; return &x;",
        "let x: &str = str\"a\"; 0",
        "let v: Vec<&str> = 0; 0",
        "match 1 { &x => 1, }",
        "for x in &main { 0 } 0",
    ] {
        let error = parse(&main_body(body), "bits.spx").expect_err(body);
        assert_eq!(error.code, "SPX-P002", "{body}: {error}");
        assert_eq!(error.message, "unexpected `&`; did you mean `&&`?");
        assert!(error.help.as_deref().unwrap().contains("borrow"), "{error}");
    }
    let method = "module test.bits;\n@id(\"a\") fn a(&self) -> i64 { 0 }\n";
    assert_eq!(parse(method, "bits.spx").unwrap_err().code, "SPX-P002");
}

/// A prefix before the literal minimum was dropped by the parser.
#[test]
fn prefixes_apply_to_the_signed_minimum() {
    let source = "module test.minimum;\n@id(\"m.not\") fn complement() -> i64 { ~-9223372036854775808 }\n@id(\"m.negated\") fn negated() -> i64 { - -9223372036854775808 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    parity_cases(
        source,
        &[
            ("m.not", "ok|9223372036854775807"),
            ("m.negated", "semaprax.arithmetic.v1|8"),
        ],
        false,
    );
}
