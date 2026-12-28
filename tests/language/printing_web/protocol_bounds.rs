//! #3077: one authored body, direct calls to the selected local implementations.
use semaprax::{format, formatted, graph, hir, parse, verify};

const AREAS: &str = r#"module shapes;
@id("square") record Square { @id("square.side") side: i64, }
@id("rect") record Rect { @id("rect.w") w: i64, @id("rect.h") h: i64, }
@id("shape.area") protocol Area {
    @id("shape.area.read") fn area(self: Self) -> i64;
}
@id("square.impl") impl "shape.area" for "square" {
    "shape.area.read" = "square.measure";
}
@id("rect.impl") impl "shape.area" for "rect" {
    "shape.area.read" = "rect.measure";
}
@id("square.measure") fn measure_square(s: Square) -> i64 { s.side * s.side }
@id("rect.measure") fn measure_rect(r: Rect) -> i64 { r.w * r.h }
@id("shape.total") fn total<T: Area>(a: T, b: T) -> i64 { a.area() + b.area() }
@id("main") fn main() -> i64 {
    let a = Square { side: 3 };
    let b = Rect { w: 4, h: 5 };
    total<Square>(a, a) + total(b, b)
}
"#;

#[test]
fn two_implementations_run_on_every_engine_and_round_trip() {
    let canonical = formatted(AREAS, "areas.spx").unwrap();
    assert!(canonical.contains("fn total<T: Area>(a: T, b: T)"));
    assert!(canonical.contains("a.area() + b.area()"));
    assert_eq!(formatted(&canonical, "areas.spx").unwrap(), canonical);
    let source = parse(&canonical, "areas.spx").unwrap();
    assert_eq!(format::canonical(&source), canonical);
    let graph = graph::to_json(&source).unwrap();
    assert_eq!(graph::to_json(&source).unwrap(), graph);
    let facts: serde_json::Value = serde_json::from_str(&graph).unwrap();
    let bound = &facts["protocol_bounds"][0];
    assert_eq!(bound["function"], "shape.total");
    assert_eq!(bound["parameter"], "T");
    assert_eq!(bound["protocol"], "shape.area");
    assert_eq!(bound["instances"][0]["receiver"], "square");
    assert_eq!(bound["instances"][1]["receiver"], "rect");
    for id in ["square.measure", "rect.measure"] {
        assert!(graph.matches(id).count() >= 2, "{graph}");
    }
    super::default_prints(&canonical, 58, "");
}

fn refused(source: &str, names: &[&str]) {
    let program = parse(source, "areas.spx").unwrap();
    for errors in [
        verify::verify(&program),
        hir::resolve(&program).unwrap_err(),
    ] {
        assert!(errors.iter().any(|d| d.code == "SPX-Q107"
            && names.iter().all(|word| d.message.contains(*word))), "{errors:?}");
    }
}

#[test]
fn the_receiver_needs_a_declared_implementation_even_with_a_matching_function() {
    let source = AREAS.replace(
        "@id(\"rect.impl\") impl \"shape.area\" for \"rect\" {\n    \"shape.area.read\" = \"rect.measure\";\n}",
        "",
    );
    refused(&source, &["Rect", "Area"]);
    refused(
        &source.replace("total(b, b)", "total<Rect>(b, b)"),
        &["Rect", "Area"],
    );
}

#[test]
fn an_unknown_bound_or_member_never_falls_back_to_a_free_function() {
    refused(&AREAS.replace("T: Area", "T: Size"), &["Size"]);
    refused(
        &AREAS.replace("a.area()", "a.measure_square()"),
        &["Area", "measure_square"],
    );
}

#[test]
fn a_bound_preserves_function_identity_and_checked_signatures() {
    let source = AREAS.replace("measure_square", "renamed");
    let program = parse(&source, "areas.spx").unwrap();
    hir::resolve(&program).unwrap();
    refused(
        &source.replace("fn renamed(s: Square)", "fn renamed(s: Rect)"),
        &["signature"],
    );
    let wrong = parse(
        &AREAS.replace("total(b, b)", "total<Square>(b, b)"),
        "areas.spx",
    )
    .unwrap();
    assert!(hir::resolve(&wrong).is_err());
}

#[test]
fn a_local_cannot_capture_a_protocol_target() {
    let source = AREAS.replace(
        "a.area() + b.area()",
        "let measure_square = 99; a.area() + b.area()",
    );
    refused(&source, &["shadows", "Area"]);
}
