//! The native verified-source handoff keeps the ordinary emitter's checks.
use semaprax::{codegen, parse, verify::VerifiedSource};

const PURE: &str = r#"module handoff.pure;
@id("app.main") fn main() -> i64 { 40 + 2 }
"#;
const PRINT: &str = r#"module handoff.printing;
@id("app.main") fn main() -> i64 { println("checked"); 0 }
"#;
const OWN: &str = r#"module handoff.owning;
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 { 42 }
@id("app.main") fn main() -> i64 {
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
}
"#;
const PROTOCOL: &str = r#"module handoff.protocol;
@id("geometry.point") record Point { @id("geometry.point.x") x: i64, }
@id("geometry.read-x") protocol ReadX { @id("geometry.read-x.get") fn get(self: Self) -> i64; }
@id("geometry.point.read-x") impl "geometry.read-x" for "geometry.point" { "geometry.read-x.get" = "geometry.point.get"; }
@id("geometry.point.get") fn get(point: Point) -> i64 { point.x }
@id("geometry.total") fn total<T: ReadX>(a: T, b: T) -> i64 { a.get() + b.get() }
@id("app.main") fn main() -> i64 { total<Point>(Point { x: 4 }, Point { x: 7 }) }
"#;

#[test]
fn verified_native_matches_ordinary_emission_and_refuses_bad_sources() {
    for (name, source) in [("pure", PURE), ("owning", OWN), ("protocol", PROTOCOL)] {
        let ast = parse(source, "verified.spx").unwrap();
        let expected = codegen::emit_c(&ast).unwrap_or_else(|error| panic!("{name}: {error}"));
        let checked = VerifiedSource::check(ast).unwrap();
        assert_eq!(
            codegen::emit_verified_c(&checked).unwrap(),
            expected,
            "{name}"
        );
    }
    let ast = parse(PRINT, "verified.spx").unwrap();
    let expected = codegen::emit_c_with_source_command(&ast).unwrap();
    let checked = VerifiedSource::check(ast).unwrap();
    assert_eq!(
        codegen::emit_verified_c_with_source_command(&checked).unwrap(),
        expected
    );

    let invalid = parse(&PURE.replace("40 + 2", "missing + true"), "bad.spx").unwrap();
    let expected: Vec<_> = semaprax::verify::verify(&invalid)
        .iter()
        .map(|d| d.json())
        .collect();
    assert!(!expected.is_empty());
    let actual: Vec<_> = VerifiedSource::check(invalid)
        .unwrap_err()
        .iter()
        .map(|d| d.json())
        .collect();
    assert_eq!(actual, expected);
}
