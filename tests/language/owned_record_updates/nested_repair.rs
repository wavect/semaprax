//! Repair of a nested owned byte record (#4215): after definite moves of a
//! direct field, a whole subtree or a descendant leaf, one direct-field
//! replacement per missing path rebuilds the root. Every remaining live leaf
//! is staged under its complete field path, in recursive declaration order.
use super::super::owned_record_outcomes::agrees;
use super::super::printing_web::{default_fails, ARITHMETIC};
use semaprax::cleanup::FieldLivenessShape;
use semaprax::cleanup_plan::{CleanupPlace, CleanupTransition, FinalizeAction, StorageId};
use semaprax::hir::{self, ExpressionId, ResolvedExprKind, ResolvedFunction, ResolvedStatement};
use semaprax::{format, graph, parse, verify};
use serde_json::{json, Value};

// leaf 328; subtree 127; direct 21; mixed 1067; empty swaps both leaves for 312.
const VALUE: i64 = 328 + 127 + 21 + 1067 + 312;
const SOURCE: &str = r#"module test.nested_repair;

@id("leaf")
record Leaf {
    @id("leaf.payload")
    payload: Bytes,
    @id("leaf.spare")
    spare: Bytes,
    @id("leaf.marker")
    marker: i64,
}

@id("env")
record Envelope {
    @id("env.left")
    left: Leaf,
    @id("env.right")
    right: Leaf,
    @id("env.trailing")
    trailing: Bytes,
    @id("env.n")
    n: i64,
}

@id("env.fresh")
fn fresh(marker: i64) -> Leaf {
    Leaf { payload: bytes_zeroed(3usize), spare: bytes_zeroed(1usize), marker: marker }
}

@id("env.make")
fn make() -> Envelope {
    Envelope {
        left: Leaf { payload: bytes_zeroed(1usize), spare: bytes_zeroed(2usize), marker: 1 },
        right: Leaf { payload: bytes_zeroed(3usize), spare: bytes_zeroed(4usize), marker: 2 },
        trailing: bytes_zeroed(5usize),
        n: 3,
    }
}

@id("env.leaf")
fn leaf(packet: own Envelope) -> i64 {
    let old = packet.left.payload;
    let repaired = packet with { left: Leaf { payload: bytes_zeroed(3usize), spare: bytes_zeroed(1usize), marker: 8 } };
    repaired.left.marker + repaired.right.marker * 10 + repaired.n * 100
}

@id("env.subtree")
fn subtree(packet: own Envelope) -> i64 {
    let old = packet.left;
    let repaired = packet with { left: fresh(7) };
    repaired.left.marker + repaired.right.marker * 10 + old.marker * 100
}

@id("env.direct")
fn direct(packet: own Envelope) -> i64 {
    let old = packet.trailing;
    let repaired = packet with { trailing: bytes_zeroed(6usize) };
    let score = repaired.left.marker + repaired.right.marker * 10;
    score + empty(repaired)
}

@id("env.mixed")
fn mixed(packet: own Envelope, divisor: i64) -> i64 {
    let a = packet.left.spare;
    let b = packet.right;
    let repaired = packet with { right: fresh(6), left: fresh(7), n: 40 / divisor };
    repaired.left.marker + repaired.right.marker * 10 + repaired.n * 100
}

@id("env.empty")
fn empty(packet: own Envelope) -> i64 {
    let a = packet.left;
    let b = packet.right;
    let c = packet.trailing;
    let repaired = packet with { trailing: c, right: a, left: b };
    repaired.left.marker + repaired.right.marker * 10 + repaired.n * 100
}

@id("env.failure")
fn failure() -> i64 {
    mixed(make(), 0)
}

@id("app.main")
fn main() -> i64 {
    leaf(make()) + subtree(make()) + direct(make()) + mixed(make(), 4)
}
"#;

/// The base of the function's only record update.
fn update_base(function: &ResolvedFunction) -> ExpressionId {
    let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
        panic!("{} has no block body", function.id.as_str())
    };
    statements
        .iter()
        .find_map(|statement| {
            let ResolvedStatement::Let { value, .. } = statement else {
                return None;
            };
            match &value.kind {
                ResolvedExprKind::UpdateRecord { base, .. } => Some(base.id.clone()),
                _ => None,
            }
        })
        .expect("one record update")
}

/// Both ends of every transfer staged at `base`, in plan order.
fn staged<'a>(
    function: &'a mut ResolvedFunction,
    base: &ExpressionId,
) -> Vec<(&'a mut CleanupPlace, &'a mut CleanupPlace)> {
    function
        .cleanup_plan
        .blocks
        .iter_mut()
        .flat_map(|block| &mut block.transitions)
        .filter_map(|transition| match transition {
            CleanupTransition::Transfer {
                at,
                source,
                destination,
                ..
            } if *at == *base => Some((source, destination)),
            _ => None,
        })
        .collect()
}

fn canonical_program() -> semaprax::ast::Program {
    let parsed = parse(SOURCE, "nested-repair.spx").unwrap();
    let canonical = format::canonical(&parsed);
    assert!(canonical.contains("let repaired = packet with { left: fresh(7) };"));
    assert!(canonical.contains(
        "let repaired = packet with { right: fresh(6), left: fresh(7), n: 40 / divisor };"
    ));
    let program = parse(&canonical, "nested-repair.spx").unwrap();
    assert_eq!(format::canonical(&program), canonical);
    assert_eq!(graph::revision(&parsed), graph::revision(&program));
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    program
}

#[test]
fn graph_v30_stages_each_live_leaf_under_its_full_path_in_declaration_order() {
    let program = canonical_program();
    let resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();
    let document: Value = serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
    assert_eq!(document["schema"], "semaprax.graph.v30");

    let cases: [(&str, &[&[&str]]); 5] = [
        // The retained spare of the displaced left subtree is still staged,
        // and the right subtree of the same nominal type keeps both leaves.
        (
            "env.leaf",
            &[
                &["env.left", "leaf.spare"],
                &["env.right", "leaf.payload"],
                &["env.right", "leaf.spare"],
                &["env.trailing"],
            ],
        ),
        (
            "env.subtree",
            &[
                &["env.right", "leaf.payload"],
                &["env.right", "leaf.spare"],
                &["env.trailing"],
            ],
        ),
        (
            "env.direct",
            &[
                &["env.left", "leaf.payload"],
                &["env.left", "leaf.spare"],
                &["env.right", "leaf.payload"],
                &["env.right", "leaf.spare"],
            ],
        ),
        ("env.empty", &[]),
        // Staging follows declaration order, not authored replacement order.
        (
            "env.mixed",
            &[&["env.left", "leaf.payload"], &["env.trailing"]],
        ),
    ];
    for (id, paths) in cases {
        let function = resolved
            .functions
            .iter()
            .find(|f| f.id.as_str() == id)
            .unwrap();
        let base = update_base(function);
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
            .filter(|t| t["kind"] == "transfer" && t["at"] == base.as_str())
            .cloned()
            .collect();
        let expected: Vec<_> = paths
            .iter()
            .map(|path| {
                json!({
                    "kind": "transfer", "at": base.as_str(),
                    "source": {"kind":"cleanup_place", "storage":{"kind":"value", "value":function.params[0].id.as_str()}, "projections":path},
                    "destination": {"kind":"cleanup_place", "storage":{"kind":"temporary", "expression":base.as_str()}, "projections":path}
                })
            })
            .collect();
        assert_eq!(transfers, expected, "{id}");
    }
}

#[test]
fn replay_rejects_forged_paths_omitted_leaves_and_cleanup_of_a_moved_leaf() {
    let program = canonical_program();
    let resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();
    let index = resolved
        .functions
        .iter()
        .position(|f| f.id.as_str() == "env.leaf")
        .unwrap();
    let function = &resolved.functions[index];
    let base = update_base(function);

    // 0: the moved left payload. 1: the right spare, staged twice. 2: the
    // leaf identity without its root prefix.
    for forgery in 0..3 {
        let mut hostile = resolved.clone();
        let mut live = staged(&mut hostile.functions[index], &base);
        assert_eq!(live.len(), 4);
        let right = live[1].0.projections[0].clone();
        let payload = live[1].0.projections[1].clone();
        assert_eq!(
            (right.as_str(), payload.as_str()),
            ("env.right", "leaf.payload")
        );
        let (source, destination) = &mut live[0];
        for place in [&mut **source, &mut **destination] {
            match forgery {
                0 => place.projections[1] = payload.clone(),
                1 => place.projections[0] = right.clone(),
                _ => {
                    place.projections.remove(0);
                }
            }
        }
        assert_eq!(
            hir::validate(&hostile).unwrap_err().code,
            "SPX-H006",
            "forgery {forgery}"
        );
    }

    // A retained leaf must be staged even though its subtree is displaced.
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
    assert!(omitted);
    assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");

    // Finalize the moved leaf again through its real flag and lifecycle.
    let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
        panic!()
    };
    let ResolvedStatement::Let { binding: old, .. } = &statements[0] else {
        panic!()
    };
    let packet = StorageId::Value(function.params[0].id.clone());
    let slot = function
        .cleanup_plan
        .slots
        .iter()
        .find(|slot| slot.storage == packet)
        .unwrap();
    let mut shape = &slot.field_liveness_shape;
    let mut projections = Vec::new();
    for name in ["env.left", "leaf.payload"] {
        let FieldLivenessShape::Record { fields, .. } = shape else {
            panic!("{name} has no record parent")
        };
        let field = fields.iter().find(|f| f.field.as_str() == name).unwrap();
        projections.push(field.field.clone());
        shape = &field.shape;
    }
    let FieldLivenessShape::Leaf { flag, lifecycle } = shape else {
        panic!()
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
        .expect("old still owns the original left payload at scope exit");
    exit.finalize_in_order.push(FinalizeAction {
        source: CleanupPlace {
            storage: packet,
            projections,
        },
        lifecycle_id: lifecycle.clone(),
        guard_flag: *flag,
        active_case: None,
    });
    assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
}

#[test]
fn nested_repairs_agree_and_settle_each_owner_once_on_every_engine() {
    agrees(SOURCE, "env", VALUE);
}

#[test]
fn a_late_failure_after_both_replacements_keeps_the_division_error() {
    let (prefix, _) = SOURCE.split_once("fn main()").unwrap();
    let source = format!("{prefix}fn main() -> i64 {{ failure() }}\n");
    default_fails(&source, ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[test]
fn only_definite_fully_covered_loan_free_moves_can_be_repaired() {
    const SCORE: &str = r#"
@id("env.score")
fn score(packet: own Envelope) -> i64 { packet.left.marker + packet.right.marker * 10 + packet.n * 100 }
"#;
    for (body, code) in [
        // Incomplete reads of a partially moved root or subtree.
        ("let old = packet.left.payload; score(packet)", "SPX-O109"),
        ("let old = packet.left.payload; let kept = packet.left; score(packet with { left: fresh(1) }) + kept.marker", "SPX-O109"),
        // A missing path that no replacement, or only a sibling's, covers.
        ("let old = packet.left.payload; score(packet with { right: fresh(1) })", "SPX-O109"),
        ("let old = packet.left.payload; score(packet with { trailing: bytes_zeroed(1usize) })", "SPX-O109"),
        ("let a = packet.left.payload; let b = packet.right; score(packet with { left: fresh(1) })", "SPX-O109"),
        // An initializer reading its own base is staged before the update.
        ("let old = packet.left.payload; score(packet with { left: Leaf { payload: packet.trailing, spare: bytes_zeroed(1usize), marker: 1 } })", "SPX-O109"),
        // A missing root and reuse of a repaired one.
        ("let old = packet; score(packet with { left: fresh(1) })", "SPX-O101"),
        ("let old = packet.left.payload; let fixed = packet with { left: fresh(1) }; score(packet)", "SPX-O101"),
        // An uncertain join.
        ("let old = if pick { packet.left.payload } else { bytes_zeroed(1usize) }; score(packet with { left: fresh(1) })", "SPX-O110"),
        // A definitely incomplete parent with different missing leaves.
        ("let old = if pick { packet.left.payload } else { packet.left.spare }; score(packet with { left: fresh(1) })", "SPX-O109"),
        // A live loan of a retained sibling leaf.
        ("let old = packet.left.payload; let view = bytes_as_slice(packet.right.payload); let fixed = packet with { left: fresh(1) }; score(fixed) + (byte_len(view) as i64)", "SPX-T265"),
    ] {
        let source = format!("{SOURCE}{SCORE}\n@id(\"env.bad\") fn bad(packet: own Envelope, pick: bool) -> i64 {{ {body} }}\n");
        let parsed = parse(&source, "nested-repair-bad.spx").unwrap();
        let diagnostics = verify::verify(&parsed);
        assert!(diagnostics.iter().any(|d| d.code == code), "{body}: {diagnostics:?}");
    }

    // Even an untouched generic sibling takes the root outside this rule.
    let generic = r#"module test.generic_sibling;
@id("box") record Wrap<T> { @id("box.data") data: T, }
@id("packet") record Packet {
    @id("packet.data") data: Bytes,
    @id("packet.rest") rest: Wrap<Bytes>,
}
@id("packet.test") fn rebuild(packet: own Packet) -> Packet {
    let old = packet.data;
    packet with { data: old }
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let diagnostics = verify::verify(&parse(generic, "generic-sibling.spx").unwrap());
    assert!(
        diagnostics.iter().any(|d| d.code == "SPX-O109"),
        "{diagnostics:?}"
    );

    // Dotted update stays closed, before or after a move.
    for body in [
        "score(packet with { left.payload: bytes_zeroed(1usize) })",
        "let old = packet.left.payload; score(packet with { left.payload: bytes_zeroed(1usize) })",
    ] {
        let source = format!(
            "{SOURCE}{SCORE}\n@id(\"env.bad\") fn bad(packet: own Envelope) -> i64 {{ {body} }}\n"
        );
        let admitted = parse(&source, "nested-repair-dotted.spx")
            .is_ok_and(|parsed| verify::verify(&parsed).is_empty());
        assert!(!admitted, "{body}");
    }
}
