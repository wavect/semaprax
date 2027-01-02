use semaprax::cleanup::FieldLivenessShape;
use semaprax::cleanup_plan::{CleanupPlace, CleanupTransition, FinalizeAction, StorageId};
use semaprax::hir::{self, ResolvedExprKind, ResolvedStatement};
use semaprax::{format, graph, parse, verify};
use serde_json::{json, Value};

#[test]
fn repair_transfers_only_the_live_sibling_and_replay_rejects_dead_owners() {
    let source = super::FLAT.replace(
        r#"@id("app.main")"#,
        r#"@id("pair.repair")
fn repair(pair: own Pair, replacement: own Bytes) -> i64 {
    let old = pair.left;
    let fixed = pair with { left: replacement };
    score(fixed) + (byte_len(bytes_as_slice(old)) as i64)
}

@id("app.main")"#,
    );
    let parsed = parse(&source, "repair.spx").unwrap();
    let canonical = format::canonical(&parsed);
    assert!(canonical.contains("let fixed = pair with { left: replacement };"));
    let program = parse(&canonical, "repair.spx").unwrap();
    assert_eq!(format::canonical(&program), canonical);
    assert_eq!(graph::revision(&parsed), graph::revision(&program));
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    let resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();
    let index = resolved
        .functions
        .iter()
        .position(|f| f.id.as_str() == "pair.repair")
        .unwrap();
    let repair = &resolved.functions[index];
    let ResolvedExprKind::Block { statements, .. } = &repair.body.kind else {
        panic!()
    };
    let ResolvedStatement::Let { binding: old, .. } = &statements[0] else {
        panic!()
    };
    let ResolvedStatement::Let { value, .. } = &statements[1] else {
        panic!()
    };
    let ResolvedExprKind::UpdateRecord { base, .. } = &value.kind else {
        panic!()
    };

    let graph: Value = serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
    let node = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "pair.repair")
        .unwrap();
    let transfers: Vec<_> = node["cleanup"]["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|block| block["transitions"].as_array().unwrap())
        .filter(|t| t["kind"] == "transfer" && t["at"] == base.id.as_str())
        .collect();
    assert_eq!(
        transfers,
        [&json!({
            "kind": "transfer", "at": base.id.as_str(),
            "source": {"kind":"cleanup_place", "storage":{"kind":"value", "value":repair.params[0].id.as_str()}, "projections":["pair.right"]},
            "destination": {"kind":"cleanup_place", "storage":{"kind":"temporary", "expression":base.id.as_str()}, "projections":["pair.right"]}
        })]
    );

    // Use real metadata for the dead leaf so both forgeries name valid storage.
    let pair = StorageId::Value(repair.params[0].id.clone());
    let slot = repair
        .cleanup_plan
        .slots
        .iter()
        .find(|slot| slot.storage == pair)
        .unwrap();
    let FieldLivenessShape::Record { fields, .. } = &slot.field_liveness_shape else {
        panic!()
    };
    let left = fields
        .iter()
        .find(|f| f.field.as_str() == "pair.left")
        .unwrap();
    let FieldLivenessShape::Leaf { flag, lifecycle } = &left.shape else {
        panic!()
    };

    let mut hostile = resolved.clone();
    let plan = &mut hostile.functions[index].cleanup_plan;
    let transition = plan
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.transitions)
        .find(|t| matches!(t, CleanupTransition::Transfer { at, .. } if *at == base.id))
        .unwrap();
    let CleanupTransition::Transfer {
        source,
        destination,
        ..
    } = transition
    else {
        unreachable!()
    };
    source.projections[0] = left.field.clone();
    destination.projections[0] = left.field.clone();
    assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");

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
        .expect("old still owns the original left field at scope exit");
    exit.finalize_in_order.push(FinalizeAction {
        source: CleanupPlace {
            storage: pair,
            projections: vec![left.field.clone()],
        },
        lifecycle_id: lifecycle.clone(),
        guard_flag: *flag,
        active_case: None,
    });
    assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
}

#[test]
fn replay_distinguishes_each_repaired_base_and_the_intact_base_in_one_body() {
    let source = super::FLAT.replace(
        r#"@id("app.main")"#,
        r#"@id("pair.chain")
fn chain(pair: own Pair, pick: bool) -> i64 {
    let left = if pick { pair.left } else { pair.left };
    let first = pair with { left: left };
    let intact = first with { n: 2 };
    let right = intact.right;
    let second = intact with { right: right };
    let a = second.left;
    let b = second.right;
    let reversed = second with { right: a, left: b };
    score(reversed)
}

@id("app.main")"#,
    );
    let parsed = parse(&source, "chain.spx").unwrap();
    let canonical = format::canonical(&parsed);
    let program = parse(&canonical, "chain.spx").unwrap();
    assert_eq!(format::canonical(&program), canonical);
    assert_eq!(graph::revision(&parsed), graph::revision(&program));
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    let mut resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();
    let chain = resolved
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "pair.chain")
        .unwrap();
    let ResolvedExprKind::Block { statements, .. } = &chain.body.kind else {
        panic!()
    };
    let bases: Vec<_> = statements
        .iter()
        .filter_map(|statement| {
            let ResolvedStatement::Let { value, .. } = statement else {
                return None;
            };
            match &value.kind {
                ResolvedExprKind::UpdateRecord { base, .. } => Some(&base.id),
                _ => None,
            }
        })
        .collect();
    let graph: Value = serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
    let node = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "pair.chain")
        .unwrap();
    let transfers: Vec<_> = node["cleanup"]["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|block| block["transitions"].as_array().unwrap())
        .filter(|t| t["kind"] == "transfer")
        .collect();
    let expected = [
        json!([["pair.right"]]),
        json!([[]]),
        json!([["pair.left"]]),
        json!([]),
    ];
    assert_eq!(bases.len(), expected.len());
    for (base, projections) in bases.iter().zip(expected) {
        for end in ["source", "destination"] {
            let actual: Vec<_> = transfers
                .iter()
                .filter(|t| t["at"] == base.as_str())
                .map(|t| &t[end]["projections"])
                .collect();
            assert_eq!(json!(actual), projections, "{end} at {}", base.as_str());
        }
    }

    // Make the second partial transfer look like the intervening intact one.
    let transition = chain
        .cleanup_plan
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.transitions)
        .find(|t| matches!(t, CleanupTransition::Transfer { at, .. } if at == bases[2]))
        .unwrap();
    let CleanupTransition::Transfer {
        source,
        destination,
        ..
    } = transition
    else {
        unreachable!()
    };
    source.projections.clear();
    destination.projections.clear();
    assert_eq!(hir::validate(&resolved).unwrap_err().code, "SPX-H006");
}

#[test]
fn branch_local_repairs_transfer_only_the_live_leaf_and_replay_both_paths() {
    let source = super::conditional_repair_fixture();
    let parsed = parse(&source, "branch-repair.spx").unwrap();
    let canonical = format::canonical(&parsed);
    let program = parse(&canonical, "branch-repair.spx").unwrap();
    assert_eq!(format::canonical(&program), canonical);
    assert_eq!(graph::revision(&parsed), graph::revision(&program));
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();
    let index = resolved
        .functions
        .iter()
        .position(|f| f.id.as_str() == "pair.either")
        .unwrap();
    let function = &resolved.functions[index];
    let ResolvedExprKind::Block { tail, .. } = &function.body.kind else {
        panic!()
    };
    let ResolvedExprKind::If {
        then_branch,
        else_branch,
        ..
    } = &tail.kind
    else {
        panic!()
    };
    let bases: Vec<_> = [then_branch, else_branch]
        .into_iter()
        .map(|branch| {
            let ResolvedExprKind::Block { statements, .. } = &branch.kind else {
                panic!()
            };
            let ResolvedStatement::Let { value, .. } = &statements[1] else {
                panic!()
            };
            let ResolvedExprKind::UpdateRecord { base, .. } = &value.kind else {
                panic!()
            };
            base.id.clone()
        })
        .collect();
    let graph: Value = serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
    let node = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "pair.either")
        .unwrap();
    let transfers: Vec<_> = node["cleanup"]["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|block| block["transitions"].as_array().unwrap())
        .filter(|t| t["kind"] == "transfer")
        .collect();
    for (base, live, dead) in [
        (&bases[0], "pair.right", "pair.left"),
        (&bases[1], "pair.left", "pair.right"),
    ] {
        let staged: Vec<_> = transfers
            .iter()
            .filter(|t| t["at"] == base.as_str())
            .collect();
        assert_eq!(staged.len(), 1, "{base:?}");
        assert_eq!(staged[0]["source"]["projections"], json!([live]));
        assert_eq!(staged[0]["destination"]["projections"], json!([live]));
        assert_eq!(
            staged[0]["source"]["storage"]["value"],
            function.params[0].id.as_str()
        );
        assert_eq!(
            staged[0]["destination"]["storage"]["expression"],
            base.as_str()
        );

        // The dead leaf has a valid identity but must not be staged on this edge.
        let mut hostile = resolved.clone();
        let transition = hostile.functions[index]
            .cleanup_plan
            .blocks
            .iter_mut()
            .flat_map(|block| &mut block.transitions)
            .find(|t| matches!(t, CleanupTransition::Transfer { at, .. } if at == base))
            .unwrap();
        let CleanupTransition::Transfer {
            source,
            destination,
            ..
        } = transition
        else {
            unreachable!()
        };
        source.projections[0] = hir::DeclarationId::new(dead);
        destination.projections[0] = hir::DeclarationId::new(dead);
        assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
    }
}
