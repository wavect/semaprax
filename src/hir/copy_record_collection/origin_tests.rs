//! A forged origin gives no stored record a layout and no program its validity.
use super::super::renewal_probes::Work;
use super::*;
use crate::hir::owned_record_collection as pairs;
use crate::hir::{self, DeclarationId, ResolvedProgram};

const SOURCE: &str = include_str!("../../../tests/fixtures/stored-record-origins.spx");

fn checked(source: &str) -> ResolvedProgram {
    let source = crate::check(source, "origins.spx").unwrap();
    let program = hir::resolve(&source).unwrap();
    hir::validate(&program).unwrap();
    program
}

fn nominal(id: &str) -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::new(id),
        arguments: Vec::new(),
    }
}

/// Whether the plain and the metered rule admit the scalar and the owned record.
fn stored(index: &DeclarationIndex) -> [bool; 2] {
    let work: &mut Work<'_> = &mut |_| true;
    let (point, pair) = (nominal("t.point"), nominal("t.pair"));
    let points = admitted(index, &point);
    let owned = pairs::is_admitted_owned_record_collection_element(index, &pair);
    let metered = fields_with_work(index, &point, work).unwrap().is_some();
    assert_eq!(metered, points);
    let metered = pairs::element_with_work(index, &pair, work).unwrap();
    assert_eq!(metered, owned);
    [points, owned]
}

#[test]
fn an_origin_that_contradicts_the_identity_is_refused_wherever_the_type_is_stored() {
    let program = checked(SOURCE);
    assert_eq!(stored(&program.declarations), [true, true]);
    for (id, admitted) in [
        ("t.point", [false, true]),
        ("t.point.y", [false, true]),
        ("t.pair", [true, false]),
        ("t.pair.n", [true, false]),
        ("t.pair.b", [true, false]),
        // No layout of a record depends on these: the validator refuses them.
        ("t.shape", [true, true]),
        ("t.shape.at", [true, true]),
        ("t.shape.at.point", [true, true]),
    ] {
        for origin in [IdentityOrigin::Automatic, IdentityOrigin::CompilerOwned] {
            let mut forged = program.clone();
            forged
                .declarations
                .declarations
                .get_mut(&DeclarationId::new(id))
                .unwrap()
                .identity_origin = origin;
            assert_eq!(stored(&forged.declarations), admitted, "{id} {origin:?}");
            assert!(hir::validate(&forged).is_err(), "{id} {origin:?}");
        }
    }
    // A declaration of the compiler is not the program's.
    let mut forged = program.clone();
    forged
        .declarations
        .declarations
        .get_mut(&DeclarationId::new(crate::prelude::VEC_ID))
        .unwrap()
        .identity_origin = IdentityOrigin::Explicit;
    assert!(hir::validate(&forged).is_err());
}

#[test]
fn a_field_without_a_written_identity_is_stored() {
    for id in ["t.point.y", "t.pair.n", "t.shape.at.point"] {
        let source = SOURCE.replace(&format!("@id(\"{id}\")"), "");
        assert_ne!(source, SOURCE);
        assert_eq!(stored(&checked(&source).declarations), [true, true], "{id}");
    }
}

/// A variant that a vector stores (#3055) is the program's: with the origin
/// of the compiler it has no row, under either rule, and the program that
/// stores it is refused. An automatic identity is the program's too.
#[test]
fn a_variant_with_the_origin_of_the_compiler_has_no_row() {
    let source = "module t;\n@id(\"t.step\")\nvariant Step {\n    @id(\"t.step.add\") Add { @id(\"t.step.add.n\") n: i64 },\n    @id(\"t.step.stop\") Stop,\n}\n@id(\"t.main\")\nfn main() -> i64 {\n    let mut steps = vec_with_capacity<Step>(2usize);\n    steps = vec_push<Step>(steps, Step::Add { n: 41 });\n    match vec_get<Step>(steps, 0usize) {\n        Step::Add { n } => n + 1,\n        Step::Stop {} => 0,\n    }\n}\n";
    let program = checked(source);
    let step = nominal("t.step");
    let rows = |index: &DeclarationIndex| {
        let work: &mut Work<'_> = &mut |_| true;
        let row = element(index, &step);
        assert_eq!(variant_with_work(index, &step, work).unwrap(), row);
        assert_eq!(width(index, &step), row.then_some(2));
        assert!(!admitted(index, &step));
        row
    };
    assert!(rows(&program.declarations));
    let mut forged = program.clone();
    forged
        .declarations
        .declarations
        .get_mut(&DeclarationId::new("t.step"))
        .unwrap()
        .identity_origin = IdentityOrigin::CompilerOwned;
    assert!(!rows(&forged.declarations));
    assert!(hir::validate(&forged).is_err());
    let automatic = checked(&source.replace("@id(\"t.step\")\n", ""));
    let step = automatic
        .declarations
        .types_by_name
        .get("Step")
        .unwrap()
        .clone();
    assert!(element(
        &automatic.declarations,
        &ResolvedType::Nominal {
            declaration: step,
            arguments: Vec::new(),
        }
    ));
}
