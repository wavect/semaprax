//! Repair of a flat concrete generic instance (#4220): after a definite move
//! of a substituted `Bytes` field in an ordinary function, replacing that
//! field rebuilds the owner. Fields keep their declaration identities, and
//! the substituted type of each field decides what is staged.
use super::super::owned_record_outcomes::agrees;
use super::super::printing_web::{default_fails, ARITHMETIC};
use semaprax::cleanup::FieldLivenessShape;
use semaprax::cleanup_plan::{CleanupPlace, CleanupTransition, FinalizeAction, StorageId};
use semaprax::hir::{
    self, DeclarationId, ExpressionId, ResolvedExprKind, ResolvedFunction, ResolvedStatement,
    ResolvedType,
};
use semaprax::{format, graph, parse, verify};
use serde_json::{json, Value};

// flag.replace 2104; flag.late 2005; duo.replace 2034; duo.mirror 3042;
// duo.displace 2064; duo.reverse 23; duo.swap 23; tail.replace 3057.
const VALUE: i64 = 2104 + 2005 + 2034 + 3042 + 2064 + 23 + 23 + 3057;
const SOURCE: &str = r#"module test.generic_repair;

@id("pair")
record Pair<T, U> {
    @id("pair.left")
    left: T,
    @id("pair.right")
    right: U,
}

@id("flag.make")
fn flagged() -> Pair<Bytes, bool> {
    Pair<Bytes, bool> { left: bytes_zeroed(2usize), right: true }
}

@id("flag.score")
fn flag_score(pair: own Pair<Bytes, bool>) -> i64 {
    match own pair {
        Pair { left: payload, right: present } => if present { (byte_len(bytes_as_slice(payload)) as i64) + 100 } else { (byte_len(bytes_as_slice(payload)) as i64) },
    }
}

@id("flag.replace")
fn flag_replace(pair: own Pair<Bytes, bool>, replacement: own Bytes) -> i64 {
    let old = pair.left;
    let repaired = pair with { left: replacement };
    flag_score(repaired) + (byte_len(bytes_as_slice(old)) as i64) * 1000
}

@id("flag.late")
fn flag_late(pair: own Pair<Bytes, bool>, divisor: i64) -> i64 {
    let old = pair.left;
    let repaired = pair with { left: bytes_zeroed(5usize), right: 8 / divisor > 9 };
    flag_score(repaired) + (byte_len(bytes_as_slice(old)) as i64) * 1000
}

@id("duo.make")
fn duo() -> Pair<Bytes, Bytes> {
    Pair<Bytes, Bytes> { left: bytes_zeroed(2usize), right: bytes_zeroed(3usize) }
}

@id("duo.sized")
fn sized(divisor: i64) -> Bytes {
    if 8 / divisor > 1 { bytes_zeroed(6usize) } else { bytes_zeroed(1usize) }
}

@id("duo.score")
fn duo_score(pair: own Pair<Bytes, Bytes>) -> i64 {
    match own pair {
        Pair { left: first, right: second } => (byte_len(bytes_as_slice(first)) as i64) + (byte_len(bytes_as_slice(second)) as i64) * 10,
    }
}

@id("duo.replace")
fn duo_replace(pair: own Pair<Bytes, Bytes>, replacement: own Bytes) -> i64 {
    let old = pair.left;
    let repaired = pair with { left: replacement };
    duo_score(repaired) + (byte_len(bytes_as_slice(old)) as i64) * 1000
}

@id("duo.mirror")
fn duo_mirror(pair: own Pair<Bytes, Bytes>, replacement: own Bytes) -> i64 {
    let old = pair.right;
    let repaired = pair with { right: replacement };
    duo_score(repaired) + (byte_len(bytes_as_slice(old)) as i64) * 1000
}

@id("duo.displace")
fn duo_displace(pair: own Pair<Bytes, Bytes>, divisor: i64) -> i64 {
    let old = pair.left;
    let repaired = pair with { left: bytes_zeroed(4usize), right: sized(divisor) };
    duo_score(repaired) + (byte_len(bytes_as_slice(old)) as i64) * 1000
}

@id("duo.reverse")
fn duo_reverse(pair: own Pair<Bytes, Bytes>) -> i64 {
    let a = pair.left;
    let b = pair.right;
    let repaired = pair with { right: a, left: b };
    duo_score(repaired)
}

@id("duo.swap")
fn duo_swap(pair: own Pair<Bytes, Bytes>) -> i64 {
    duo_score(pair with { right: pair.left, left: pair.right })
}

@id("tail.make")
fn tailed(left: i64) -> Pair<i64, Bytes> {
    Pair<i64, Bytes> { left: left, right: bytes_zeroed(3usize) }
}

@id("tail.score")
fn tail_score(pair: own Pair<i64, Bytes>) -> i64 {
    match own pair {
        Pair { left: count, right: payload } => count + (byte_len(bytes_as_slice(payload)) as i64) * 10,
    }
}

@id("tail.replace")
fn tail_replace(pair: own Pair<i64, Bytes>, replacement: own Bytes) -> i64 {
    let old = pair.right;
    let repaired = pair with { right: replacement };
    tail_score(repaired) + (byte_len(bytes_as_slice(old)) as i64) * 1000
}

@id("pair.failure")
fn failure() -> i64 {
    duo_displace(duo(), 0)
}

@id("app.main")
fn main() -> i64 {
    flag_replace(flagged(), bytes_zeroed(4usize))
        + flag_late(flagged(), 4)
        + duo_replace(duo(), bytes_zeroed(4usize))
        + duo_mirror(duo(), bytes_zeroed(4usize))
        + duo_displace(duo(), 4)
        + duo_reverse(duo())
        + duo_swap(duo())
        + tail_replace(tailed(7), bytes_zeroed(5usize))
}
"#;

fn statements(function: &ResolvedFunction) -> &[ResolvedStatement] {
    let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
        panic!("{} has no block body", function.id.as_str())
    };
    statements
}

/// The base of the function's only let-bound record update.
fn update_base(function: &ResolvedFunction) -> &hir::ResolvedExpr {
    statements(function)
        .iter()
        .find_map(|statement| {
            let ResolvedStatement::Let { value, .. } = statement else {
                return None;
            };
            match &value.kind {
                ResolvedExprKind::UpdateRecord { base, .. } => Some(&**base),
                _ => None,
            }
        })
        .expect("one record update")
}

fn function_index(resolved: &hir::ResolvedProgram, id: &str) -> usize {
    resolved
        .functions
        .iter()
        .position(|f| f.id.as_str() == id)
        .unwrap_or_else(|| panic!("{id} is not resolved"))
}

fn instance(arguments: [ResolvedType; 2]) -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::new("pair"),
        arguments: arguments.into(),
    }
}

fn canonical_program() -> semaprax::ast::Program {
    let parsed = parse(SOURCE, "generic-repair.spx").unwrap();
    let canonical = format::canonical(&parsed);
    assert!(canonical.contains("Pair<Bytes, bool>"));
    assert!(canonical.contains("Pair<Bytes, Bytes>"));
    assert!(canonical.contains("Pair<i64, Bytes>"));
    assert!(canonical.contains("let repaired = pair with { left: replacement };"));
    assert!(canonical.contains("let repaired = pair with { right: a, left: b };"));
    // The parser stages the direct swap in authored read order.
    let swap = canonical
        .split("fn duo_swap(")
        .nth(1)
        .unwrap()
        .split("@id(")
        .next()
        .unwrap();
    assert!(swap.find("pair.left").unwrap() < swap.find("pair.right").unwrap());
    assert!(swap.find("pair.right").unwrap() < swap.find("pair with").unwrap());
    let program = parse(&canonical, "generic-repair.spx").unwrap();
    assert_eq!(format::canonical(&program), canonical);
    assert_eq!(graph::revision(&parsed), graph::revision(&program));
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    program
}

#[test]
fn each_concrete_layout_stages_only_its_live_substituted_byte_fields() {
    let program = canonical_program();
    let resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();
    let document: Value = serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();

    let flag = || instance([ResolvedType::Bytes, ResolvedType::Bool]);
    let duo = || instance([ResolvedType::Bytes, ResolvedType::Bytes]);
    let tail = || instance([ResolvedType::I64, ResolvedType::Bytes]);
    // (function, concrete base instance, owned fields after substitution,
    // fields staged at the update in declaration order)
    let cases: [(&str, ResolvedType, &[&str], &[&str]); 7] = [
        // `right: bool` owns nothing, so a moved `left` leaves nothing to stage.
        ("flag.replace", flag(), &["pair.left"], &[]),
        ("flag.late", flag(), &["pair.left"], &[]),
        // The same declarations under `<Bytes, Bytes>` keep a live sibling.
        (
            "duo.replace",
            duo(),
            &["pair.left", "pair.right"],
            &["pair.right"],
        ),
        (
            "duo.mirror",
            duo(),
            &["pair.left", "pair.right"],
            &["pair.left"],
        ),
        // A displaced sibling is still staged, then released at commit.
        (
            "duo.displace",
            duo(),
            &["pair.left", "pair.right"],
            &["pair.right"],
        ),
        ("duo.reverse", duo(), &["pair.left", "pair.right"], &[]),
        // `left: i64` owns nothing; the owner sits in the second slot.
        ("tail.replace", tail(), &["pair.right"], &[]),
    ];
    for (id, ty, owned, live) in cases {
        let function = &resolved.functions[function_index(&resolved, id)];
        assert_eq!(function.params[0].ty, ty, "{id}");
        let base = update_base(function);
        assert_eq!(base.ty, ty, "{id}");
        let ResolvedStatement::Let { value, .. } = statements(function)
            .iter()
            .find(|s| matches!(s, ResolvedStatement::Let { value, .. } if matches!(value.kind, ResolvedExprKind::UpdateRecord { .. })))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(value.ty, ty, "{id}");
        let ResolvedExprKind::UpdateRecord { record, fields, .. } = &value.kind else {
            unreachable!()
        };
        assert_eq!(record.as_str(), "pair", "{id}");
        assert!(!fields.is_empty(), "{id}");

        // The cleanup shape follows the substituted field types.
        let slot = function
            .cleanup_plan
            .slots
            .iter()
            .find(|slot| slot.storage == StorageId::Value(function.params[0].id.clone()))
            .unwrap_or_else(|| panic!("{id} has no slot for its owner"));
        let FieldLivenessShape::Record {
            declaration,
            fields: shape,
        } = &slot.field_liveness_shape
        else {
            panic!("{id} owner is not a record shape")
        };
        assert_eq!(declaration.as_str(), "pair", "{id}");
        let leaves: Vec<_> = shape
            .iter()
            .filter(|f| matches!(f.shape, FieldLivenessShape::Leaf { .. }))
            .map(|f| f.field.as_str())
            .collect();
        assert_eq!(leaves, owned, "{id}");
        assert!(
            shape.iter().all(|f| matches!(
                f.shape,
                FieldLivenessShape::Leaf { .. } | FieldLivenessShape::NoDrop
            )),
            "{id}"
        );

        let node = document["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .unwrap();
        let transfers: Vec<_> = node["cleanup"]["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|block| block["transitions"].as_array().unwrap())
            .filter(|t| t["kind"] == "transfer" && t["at"] == base.id.as_str())
            .cloned()
            .collect();
        let expected: Vec<_> = live
            .iter()
            .map(|field| {
                json!({
                    "kind": "transfer", "at": base.id.as_str(),
                    "source": {"kind":"cleanup_place", "storage":{"kind":"value", "value":function.params[0].id.as_str()}, "projections":[field]},
                    "destination": {"kind":"cleanup_place", "storage":{"kind":"temporary", "expression":base.id.as_str()}, "projections":[field]}
                })
            })
            .collect();
        assert_eq!(transfers, expected, "{id}");
    }
}

#[test]
fn replay_rejects_a_forged_field_an_omitted_sibling_and_cleanup_of_a_moved_field() {
    let program = canonical_program();
    let resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();

    // Stage the moved field in place of the live sibling, in both directions.
    for (id, moved) in [("duo.replace", "pair.left"), ("duo.mirror", "pair.right")] {
        let index = function_index(&resolved, id);
        let base: ExpressionId = update_base(&resolved.functions[index]).id.clone();
        let moved = DeclarationId::new(moved);

        let mut hostile = resolved.clone();
        let mut forged = 0;
        for transition in hostile.functions[index]
            .cleanup_plan
            .blocks
            .iter_mut()
            .flat_map(|block| &mut block.transitions)
        {
            if let CleanupTransition::Transfer {
                at,
                source,
                destination,
                ..
            } = transition
            {
                if *at == base {
                    assert_eq!(source.projections.len(), 1, "{id}");
                    source.projections[0] = moved.clone();
                    destination.projections[0] = moved.clone();
                    forged += 1;
                }
            }
        }
        assert_eq!(forged, 1, "{id}");
        assert_eq!(
            hir::validate(&hostile).unwrap_err().code,
            "SPX-H006",
            "{id}"
        );

        // The live sibling must be staged.
        let mut hostile = resolved.clone();
        let mut omitted = false;
        for block in &mut hostile.functions[index].cleanup_plan.blocks {
            block.transitions.retain(|t| {
                let hit =
                    !omitted && matches!(t, CleanupTransition::Transfer { at, .. } if *at == base);
                omitted |= hit;
                !hit
            });
        }
        assert!(omitted, "{id}");
        assert_eq!(
            hir::validate(&hostile).unwrap_err().code,
            "SPX-H006",
            "{id}"
        );
    }

    // Finalize the moved field again through its real flag and lifecycle, on
    // every layout.
    for (id, moved) in [
        ("flag.replace", "pair.left"),
        ("duo.replace", "pair.left"),
        ("tail.replace", "pair.right"),
    ] {
        let index = function_index(&resolved, id);
        let function = &resolved.functions[index];
        let ResolvedStatement::Let { binding: old, .. } = &statements(function)[0] else {
            panic!()
        };
        let pair = StorageId::Value(function.params[0].id.clone());
        let slot = function
            .cleanup_plan
            .slots
            .iter()
            .find(|slot| slot.storage == pair)
            .unwrap();
        let FieldLivenessShape::Record { fields, .. } = &slot.field_liveness_shape else {
            panic!()
        };
        let field = fields.iter().find(|f| f.field.as_str() == moved).unwrap();
        let FieldLivenessShape::Leaf { flag, lifecycle } = &field.shape else {
            panic!("{id}: {moved} is not an owned leaf")
        };

        let mut hostile = resolved.clone();
        let exit = hostile.functions[index]
            .cleanup_plan
            .exits
            .iter_mut()
            .find(|exit| {
                exit.finalize_in_order
                    .iter()
                    .any(|a| a.source.storage == StorageId::Value(old.id.clone()))
            })
            .expect("old still owns the original field at scope exit");
        exit.finalize_in_order.push(FinalizeAction {
            source: CleanupPlace {
                storage: pair,
                projections: vec![field.field.clone()],
            },
            lifecycle_id: lifecycle.clone(),
            guard_flag: *flag,
            active_case: None,
        });
        assert_eq!(
            hir::validate(&hostile).unwrap_err().code,
            "SPX-H006",
            "{id}"
        );
    }
}

#[test]
fn generic_repairs_agree_and_settle_each_owner_once_on_every_engine() {
    agrees(SOURCE, "pair", VALUE);
}

#[test]
fn a_late_failure_after_a_completed_replacement_keeps_the_division_error() {
    let (prefix, _) = SOURCE.split_once("fn main()").unwrap();
    let source = format!("{prefix}fn main() -> i64 {{ failure() }}\n");
    default_fails(&source, ARITHMETIC, "semaprax.arithmetic.v1 4");

    // The same late failure where the failing initializer is a Copy field.
    let source = format!("{prefix}fn main() -> i64 {{ flag_late(flagged(), 0) }}\n");
    default_fails(&source, ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[test]
fn only_definite_fully_covered_loan_free_moves_of_an_instance_can_be_repaired() {
    for (body, code) in [
        // An incomplete read.
        ("let old = pair.left; duo_score(pair)", "SPX-O109"),
        // A hole that no replacement, or only the sibling's, covers.
        ("let old = pair.left; duo_score(pair with { right: replacement })", "SPX-O109"),
        ("let a = pair.left; let b = pair.right; duo_score(pair with { left: a })", "SPX-O109"),
        // An initializer reading its own base is staged before the update.
        // Moving right into left leaves right missing too.
        ("let old = pair.left; duo_score(pair with { left: pair.right })", "SPX-O109"),
        // An uncertain join, and a join whose branches miss different fields.
        ("let old = if pick { pair.left } else { bytes_zeroed(1usize) }; duo_score(pair with { left: replacement })", "SPX-O110"),
        ("let old = if pick { pair.left } else { pair.right }; duo_score(pair with { left: replacement, right: old })", "SPX-O109"),
        // A missing root and reuse of a repaired one.
        ("let old = pair; duo_score(pair with { left: replacement })", "SPX-O101"),
        ("let old = pair.left; let fixed = pair with { left: replacement }; duo_score(pair)", "SPX-O101"),
        // A live loan of the retained sibling.
        ("let old = pair.left; let view = bytes_as_slice(pair.right); let fixed = pair with { left: replacement }; duo_score(fixed) + (byte_len(view) as i64)", "SPX-T265"),
    ] {
        let source = format!("{SOURCE}\n@id(\"duo.bad\") fn bad(pair: own Pair<Bytes, Bytes>, replacement: own Bytes, pick: bool) -> i64 {{ {body} }}\n");
        let parsed = parse(&source, "generic-repair-bad.spx").unwrap();
        let diagnostics = verify::verify(&parsed);
        assert!(diagnostics.iter().any(|d| d.code == code), "{body}: {diagnostics:?}");
    }

    // The other layouts: replacing only the Copy sibling covers no hole.
    for (signature, body) in [
        (
            "pair: own Pair<Bytes, bool>",
            "let old = pair.left; flag_score(pair)",
        ),
        (
            "pair: own Pair<Bytes, bool>",
            "let old = pair.left; flag_score(pair with { right: false })",
        ),
        (
            "pair: own Pair<i64, Bytes>",
            "let old = pair.right; tail_score(pair with { left: 1 })",
        ),
    ] {
        let source =
            format!("{SOURCE}\n@id(\"pair.bad\") fn bad({signature}) -> i64 {{ {body} }}\n");
        let parsed = parse(&source, "generic-repair-layout.spx").unwrap();
        let diagnostics = verify::verify(&parsed);
        assert!(
            diagnostics.iter().any(|d| d.code == "SPX-O109"),
            "{body}: {diagnostics:?}"
        );
    }
}

#[test]
fn nested_instances_and_template_bodies_stay_outside_repair() {
    // A nested instance: neither the inner hole nor the whole subtree.
    let nested = r#"
@id("wrap") record Wrap<T> { @id("wrap.value") value: T, }
@id("wrap.score") fn wrap_score(outer: own Wrap<Pair<Bytes, Bytes>>) -> i64 { 0 }
"#;
    for body in [
        "let old = outer.value.left; wrap_score(outer with { value: duo() })",
        "let old = outer.value; wrap_score(outer with { value: duo() })",
    ] {
        let source = format!("{SOURCE}{nested}\n@id(\"wrap.bad\") fn bad(outer: own Wrap<Pair<Bytes, Bytes>>) -> i64 {{ {body} }}\n");
        let admitted = parse(&source, "generic-repair-nested.spx")
            .is_ok_and(|parsed| verify::verify(&parsed).is_empty());
        assert!(!admitted, "{body}");
    }

    // The same repair written in a template body, with or without a use.
    let template = r#"
@id("pair.relay") fn relay<T>(pair: own Pair<Bytes, T>, replacement: own Bytes) -> Pair<Bytes, T> {
    let old = pair.left;
    pair with { left: replacement }
}
"#;
    for user in [
        "",
        "@id(\"pair.relayed\") fn relayed() -> i64 { flag_score(relay<bool>(flagged(), bytes_zeroed(2usize))) }\n",
    ] {
        let source = format!("{SOURCE}{template}{user}");
        let admitted = parse(&source, "generic-repair-template.spx")
            .is_ok_and(|parsed| verify::verify(&parsed).is_empty());
        assert!(!admitted, "template repair admitted (user: {})", !user.is_empty());
    }
}
