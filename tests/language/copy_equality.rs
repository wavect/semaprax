//! Structural `==` and `!=` over Copy records and payload variants that opt in
//! with `: Eq`, and over `Option<i64>`.
//!
//! One corpus returns the same value in the reference interpreter, the native C
//! backend and Node's WebAssembly engine. Each observation owns one decimal
//! digit, so a wrong digit names the comparison that failed.

use crate::backend_tools::command_available;
use std::path::Path;

use super::payload_free_variants::run_wasm;
use semaprax::{format, graph, parse, verify};

const CORPUS: &str = r#"module app.copyeq;

@id("copyeq.light")
variant Light {
    @id("copyeq.light.red")
    Red,
    @id("copyeq.light.green")
    Green,
}

@id("copyeq.point")
record Point : Eq {
    @id("copyeq.point.x")
    x: i64,
    @id("copyeq.point.y")
    y: i64,
}

@id("copyeq.segment")
record Segment : Eq {
    @id("copyeq.segment.from")
    from: Point,
    @id("copyeq.segment.to")
    to: Point,
    @id("copyeq.segment.light")
    light: Light,
}

@id("copyeq.sample")
record Sample : Eq {
    @id("copyeq.sample.level")
    level: f64,
    @id("copyeq.sample.on")
    on: bool,
}

@id("copyeq.shape")
variant Shape : Eq {
    @id("copyeq.shape.dot")
    Dot,
    @id("copyeq.shape.square")
    Square {
        @id("copyeq.shape.square.side")
        side: i64,
    },
    @id("copyeq.shape.rect")
    Rect {
        @id("copyeq.shape.rect.width")
        width: i64,
        @id("copyeq.shape.rect.height")
        height: i64,
    },
}

@id("copyeq.same")
fn same<T>(a: T, b: T) -> bool { a == b }

@id("copyeq.bit")
fn bit(held: bool) -> i64 { if held { 1 } else { 0 } }

@id("copyeq.records")
fn records() -> i64
{
    let a = Point { x: 1, y: 2 };
    let b = Point { y: 2, x: 1 };
    let c = Point { x: 1, y: 3 };
    let s = Segment { from: a, to: c, light: Light::Red {} };
    let moved = s with { light: Light::Green {} };
    let equal = bit(a == b) + bit(a != c) * 10 + bit(a == c) * 100;
    let nested = bit(s == s) * 1000 + bit(s == moved) * 10000 + bit(s != moved) * 100000;
    equal + nested + bit(a == b && b == a) * 1000000
}

@id("copyeq.variants")
fn variants() -> i64
{
    let dot = Shape::Dot {};
    let small = Shape::Square { side: 2 };
    let large = Shape::Square { side: 3 };
    let flat = Shape::Rect { width: 2, height: 3 };
    let tall = Shape::Rect { width: 3, height: 2 };
    let cases = bit(dot == Shape::Dot {}) + bit(dot == small) * 10 + bit(small == flat) * 100;
    let payloads = bit(small == Shape::Square { side: 2 }) * 1000 + bit(small != large) * 10000;
    cases + payloads + bit(flat == tall) * 100000 + bit(flat != tall) * 1000000
}

@id("copyeq.options")
fn options() -> i64
{
    let none = Option<i64>::None {};
    let one = Option<i64>::Some { value: 1 };
    let zero = Option<i64>::Some { value: 0 };
    bit(none == Option<i64>::None {}) + bit(one == Option<i64>::Some { value: 1 }) * 10 + bit(one != zero) * 100 + bit(none == zero) * 1000
}

@id("copyeq.floats")
fn floats() -> i64
{
    let zero = 0.0;
    let nan = zero / zero;
    let odd = Sample { level: nan, on: true };
    let plus = Sample { level: 0.0, on: true };
    let minus = Sample { level: -0.0, on: true };
    bit(odd == odd) + bit(odd != odd) * 10 + bit(plus == minus) * 100
}

@id("copyeq.order")
fn order() -> i64
{
    let mut log = 0;
    let mut p = Point { x: 1, y: 2 };
    let first = p == { log = log * 10 + 1; p = Point { x: 9, y: 9 }; Point { x: 1, y: 2 } };
    let second = { log = log * 10 + 2; p } != { log = log * 10 + 3; Point { x: 9, y: 9 } };
    log * 100 + bit(first) * 10 + bit(second)
}

@id("copyeq.tag-order")
fn tag_order() -> i64
{
    let mut tag = Light::Red {};
    if tag == { tag = Light::Green {}; Light::Red {} } { 1 } else { 0 }
}

@id("copyeq.generic")
fn generic() -> i64
{
    let a = Point { x: 4, y: 5 };
    let square = Shape::Square { side: 7 };
    bit(same<Point>(a, a)) + bit(same<Point>(a, Point { x: 5, y: 4 })) * 10 + bit(same<Shape>(square, square)) * 100 + bit(same<Shape>(square, Shape::Dot {})) * 1000
}

@id("copyeq.stress")
fn stress() -> i64
{
    let goal = Point { x: 50, y: 100 };
    let mut hits = 0;
    for i in 0..100 {
        let p = Point { x: i, y: i * 2 };
        if p == goal { hits += 1; }
        if p != goal { hits += 10; }
    }
    hits + goal.x
}
"#;

const MAIN: &str = r#"
@id("app.main")
fn main() -> i64
{
    PROBE()
}
"#;

const PROBES: [(&str, &str); 8] = [
    ("records", "1101011"),
    ("variants", "1011001"),
    ("options", "111"),
    ("floats", "110"),
    ("order", "12310"),
    ("tag_order", "1"),
    ("generic", "101"),
    ("stress", "1041"),
];

fn program(probe: &str) -> String {
    [CORPUS, &MAIN.replace("PROBE", probe)].concat()
}

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&parse(source, Path::new("copyeq-refused.spx")).unwrap())
        .into_iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .collect()
}

#[test]
fn copy_equality_round_trips_and_reaches_the_graph() {
    let source = program("records");
    let parsed = parse(&source, Path::new("copyeq.spx")).unwrap();
    let found = errors(&source);
    assert!(found.is_empty(), "{found:?}");
    let canonical = format::canonical(&parsed);
    assert!(canonical.contains("record Point : Eq {"), "{canonical}");
    assert!(canonical.contains("variant Shape : Eq {"), "{canonical}");
    let again = parse(&canonical, Path::new("copyeq.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(graph::revision(&parsed), graph::revision(&again));

    let json = graph::to_json(&parsed).unwrap();
    assert_eq!(json, graph::to_json(&parsed).unwrap());
    let wire: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        wire["derived_equality"],
        serde_json::json!([
            "copyeq.point",
            "copyeq.segment",
            "copyeq.sample",
            "copyeq.shape"
        ])
    );
    let mut pending = vec![&wire];
    let mut compared = std::collections::BTreeSet::new();
    while let Some(value) = pending.pop() {
        match value {
            serde_json::Value::Object(object) => {
                let nominal = object
                    .get("left")
                    .and_then(|left| left["type_id"].as_str())
                    .filter(|ty| ty.starts_with("nominal:"));
                if let (Some("binary"), Some(ty)) =
                    (object.get("kind").and_then(|kind| kind.as_str()), nominal)
                {
                    assert_eq!(object["type_id"], "bool");
                    assert_eq!(object["right"]["type_id"], ty);
                    compared.insert(ty.to_owned());
                }
                pending.extend(object.values());
            }
            serde_json::Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    for owner in [
        "copyeq.point",
        "copyeq.segment",
        "copyeq.shape",
        "core.option",
    ] {
        assert!(
            compared.iter().any(|ty| ty.contains(owner)),
            "{owner}: {compared:?}"
        );
    }
}

#[test]
fn copy_equality_interpreter() {
    for (probe, expected) in PROBES {
        let parsed = crate::probes::interpret_main(&program(probe), probe);
        let outcome = &parsed["payload"]["outcome"];
        assert_eq!(outcome["kind"], "returned", "{probe}: {parsed}");
        assert_eq!(outcome["value"], expected, "{probe}: {parsed}");
    }
}

#[test]
fn copy_equality_native() {
    if !command_available("clang") {
        return;
    }
    for (probe, expected) in PROBES {
        let (success, stdout, stderr) = crate::probes::native_cli(&program(probe), probe);
        assert!(success, "{probe}: {stderr}");
        assert_eq!(stdout, expected, "{probe}");
    }
}

#[test]
fn copy_equality_core_wasm() {
    for (probe, expected) in PROBES {
        if let Some(stdout) = run_wasm(&program(probe), probe) {
            assert_eq!(stdout, expected, "{probe}");
        }
    }
}

/// The concrete counterexample of a contract: a changed payload fails the
/// postcondition at run time on the compiled backends.
#[test]
fn copy_equality_contract_fails_for_a_changed_payload() {
    let source = |side: i64| {
        format!(
            "{CORPUS}\n@id(\"copyeq.keep\")\nfn keep(shape: Shape, side: i64) -> Shape\n    \
             ensures result == shape\n{{\n    Shape::Square {{ side: side }}\n}}\n\n\
             @id(\"app.main\")\nfn main() -> i64\n{{\n    \
             bit(keep(Shape::Square {{ side: 2 }}, {side}) == Shape::Square {{ side: 2 }})\n}}\n"
        )
    };
    if let Some(stdout) = run_wasm(&source(2), "copyeq-contract-ok") {
        assert_eq!(stdout, "1");
        let failed = run_wasm(&source(3), "copyeq-contract-failing").unwrap();
        assert_eq!(failed, "contract-failure");
    }
    if command_available("clang") {
        let (success, stdout, stderr) = crate::probes::native_cli(&source(2), "copyeq-ok");
        assert!(success, "{stderr}");
        assert_eq!(stdout, "1");
        let (success, _, stderr) = crate::probes::native_cli(&source(3), "copyeq-failing");
        assert!(!success);
        assert!(stderr.contains("copyeq.keep"), "{stderr}");
    }
}

#[test]
fn copy_equality_refusals_are_spx_t207() {
    let refused = |declarations: &str, body: &str| {
        let source = format!(
            "module app.refused;\n{declarations}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {body}\n}}\n"
        );
        let found = errors(&source);
        assert!(!found.is_empty(), "accepted: {source}");
        assert_eq!(found[0].code, "SPX-T207", "{source}: {found:?}");
        found[0].message.to_string()
    };
    let point = "@id(\"p\") record P { @id(\"p.x\") x: i64, }";
    let derived = "@id(\"p\") record P : Eq { @id(\"p.x\") x: i64, }";
    let twin = "@id(\"q\") record Q : Eq { @id(\"q.x\") x: i64, }";

    // No opt-in: a wrapper of a secret or an identity keeps its refusal.
    refused(point, "if (P { x: 1 } == P { x: 1 }) { 1 } else { 0 }");
    // The same fields under another identity are another type.
    assert_eq!(
        refused(
            &format!("{derived}\n{twin}"),
            "if (P { x: 1 } == Q { x: 1 }) { 1 } else { 0 }"
        ),
        "equality operands must have the same type"
    );
    // An opt-in that no comparison could use is refused at the declaration.
    for (declarations, reason) in [
        (
            "@id(\"n\") record N : Eq { @id(\"n.s\") s: string, }".to_owned(),
            "`string` is not a Copy scalar",
        ),
        (
            format!("{point}\n@id(\"o\") record O : Eq {{ @id(\"o.p\") p: P, }}"),
            "`P` does not declare `: Eq`",
        ),
        (
            "@id(\"g\") record G<T> : Eq { @id(\"g.v\") v: T, }".to_owned(),
            "the declaration is generic",
        ),
    ] {
        let message = refused(&declarations, "0");
        assert!(message.contains(reason), "{message}");
    }
    let wrong = "module app.wrong;\nrecord P : Ord { x: i64, }\nfn main() -> i64 { 0 }\n";
    let error = parse(wrong, Path::new("wrong.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-P106");
}

/// `ResolvedProgram` exposes its types and its index, so a caller can put the
/// inventory of a program without `: Eq` under a checked comparison.
#[test]
fn hir_validation_refuses_a_substituted_inventory_without_the_opt_in() {
    use semaprax::hir;
    let resolved = |declaration: &str, body: &str| {
        let source = format!(
            "module app.hostile;\n{declaration}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {body}\n}}\n"
        );
        hir::resolve(&parse(&source, Path::new("copyeq-hostile.spx")).unwrap()).unwrap()
    };
    for (declaration, value) in [
        (
            "@id(\"p\") record P : Eq { @id(\"p.x\") x: i64, }",
            "P { x: 1 }",
        ),
        (
            "@id(\"p\") variant P : Eq { @id(\"p.a\") A { @id(\"p.a.x\") x: i64, }, @id(\"p.b\") B, }",
            "P::A { x: 1 }",
        ),
    ] {
        let compared = resolved(
            declaration,
            &format!("let a = {value}; if a == a {{ 1 }} else {{ 0 }}"),
        );
        hir::validate(&compared).unwrap();
        let derived = resolved(declaration, "0");
        let plain = resolved(&declaration.replace(" : Eq", ""), "0");

        // Control: the substitution itself is coherent when the opt-in is there.
        let mut program = compared.clone();
        program.types = derived.types.clone();
        program.declarations = derived.declarations.clone();
        hir::validate(&program).unwrap();

        // The same shape and identities without the opt-in.
        program.types = plain.types.clone();
        program.declarations = plain.declarations.clone();
        let error = hir::validate(&program).unwrap_err();
        assert_eq!(error.code, "SPX-H006");
        assert!(error.message.contains("derives `Eq`"), "{error:?}");

        // Only one of the two inventories.
        for types_only in [true, false] {
            let mut program = compared.clone();
            if types_only {
                program.types = plain.types.clone();
            } else {
                program.declarations = plain.declarations.clone();
            }
            let error = hir::validate(&program).unwrap_err();
            assert!(error.message.contains("disagrees"), "{error:?}");
        }
    }
}

#[test]
fn generic_equality_rechecks_the_requested_nominal_instance() {
    let source = r#"module generic.eq;
@id("generic.plain") record Plain { @id("generic.plain.x") x: i64, }
@id("generic.same") fn same<T>(a: T, b: T) -> bool { a == b }
@id("app.main") fn main() -> i64 {
    let a = Plain { x: 1 };
    if same<Plain>(a, a) { 0 } else { 1 }
}
"#;
    let found = errors(source);
    assert!(
        found.iter().any(|diagnostic| diagnostic.code == "SPX-T207"),
        "{found:?}"
    );
}
