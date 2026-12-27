use super::{
    compact, invalid_projection, member, project, project_context_options, render,
    workspace_analysis, Diagnostic, Output, Path, Value, SCHEMA_V1,
};
use serde_json::json;
use std::fmt::Write as _;

// Freeze the original complete positional projection, including its refusal.
fn previous(full: &str, max_bytes: usize) -> Result<String, Vec<Diagnostic>> {
    let full: Value = serde_json::from_str(full).map_err(|_| invalid_projection())?;
    if member(&full, "schema")? != "semaprax.project-semantic-context.v1" {
        return Err(invalid_projection());
    }
    let target = member(&full, "target")?;
    let target = json!([
        member(target, "id")?,
        member(target, "declaration_kind")?,
        member(target, "path")?,
        member(target, "module")?
    ]);
    let query = member(&full, "query")?;
    let query = json!([
        member(query, "direction")?,
        member(query, "depth")?,
        max_bytes,
        member(query, "max_nodes")?,
        member(query, "max_bytes")?
    ]);
    let nodes = member(&full, "nodes")?
        .as_array()
        .ok_or_else(invalid_projection)?
        .iter()
        .map(|node| {
            Ok(json!([
                member(node, "id")?,
                member(node, "kind")?,
                member(node, "declaration_kind")?,
                member(node, "path")?,
                member(node, "module")?,
                member(node, "minimum_depth")?,
                member(node, "reached_by")?
            ]))
        })
        .collect::<Result<Vec<_>, Vec<Diagnostic>>>()?;
    let edges = member(&full, "edges")?
        .as_array()
        .ok_or_else(invalid_projection)?
        .iter()
        .map(|edge| {
            Ok(json!([
                member(edge, "kind")?,
                member(edge, "caller")?,
                member(edge, "target")?,
                member(edge, "caller_path")?,
                member(edge, "target_path")?,
                member(edge, "site")?,
                member(edge, "expression")?
            ]))
        })
        .collect::<Result<Vec<_>, Vec<Diagnostic>>>()?;
    let budget = member(&full, "budget")?;
    let budget = json!([
        member(budget, "used_nodes")?,
        member(budget, "used_edges")?,
        member(budget, "used_depth")?
    ]);
    let mut compact = String::new();
    write!(
        compact,
        "{{\"schema\":{},\"project_revision\":{},\"graph_revision\":{},\"context_revision\":{},\"target\":{target},\"query\":{query},\"nodes\":{},\"edges\":{},\"truncation\":{},\"frontier\":{},\"budget\":{budget},\"authority\":false}}",
        json!(SCHEMA_V1),
        member(&full, "project_revision")?,
        member(&full, "project_graph_digest")?,
        member(&full, "artifact_digest")?,
        Value::Array(nodes),
        Value::Array(edges),
        member(&full, "truncation")?,
        member(&full, "frontier")?,
    )
    .expect("writing to a string cannot fail");
    if compact.len() > max_bytes {
        return Err(vec![Diagnostic::io(
            "SPX-G004",
            format!(
                "Project context requires {} output bytes but max_bytes is {max_bytes}",
                compact.len()
            ),
        )]);
    }
    Ok(compact)
}

fn fixture(edges: usize) -> Value {
    let path = "src/é😀\n\t\"\\\0.spx";
    let edge = json!({
        "kind": "calls", "caller": "self", "target": "other", "caller_path": path,
        "target_path": "src/lib.spx", "site": {"start": 10, "end": 42}, "expression": null
    });
    json!({
        "schema": "semaprax.project-semantic-context.v1",
        "project_revision": "one", "project_graph_digest": "two", "artifact_digest": "three",
        "target": {"id": "self", "declaration_kind": "function", "path": path, "module": "mod"},
        "query": {"direction": "both", "depth": 2, "max_nodes": 16, "max_bytes": 16777216},
        "nodes": [{"id": "self", "kind": "declaration", "declaration_kind": "function",
            "path": path, "module": "mod", "minimum_depth": 0, "reached_by": ["root"]}],
        "edges": vec![edge; edges],
        "budget": {"used_nodes": 1, "used_edges": edges, "used_depth": 0},
        "truncation": {"truncated": true, "reasons": ["depth"]},
        "frontier": [{"id": "other", "nested": [true, false, 1, null, path]}]
    })
}

fn same_refusal(full: &str, limit: usize) -> String {
    let old = previous(full, limit).unwrap_err();
    let new = compact(full, limit).unwrap_err();
    assert_eq!(old.len(), 1);
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].code, "SPX-G004");
    assert_eq!(new[0].code, old[0].code);
    assert_eq!(new[0].message, old[0].message);
    new[0].message.to_string()
}

#[test]
fn compact_matches_complete_projection_at_exact_and_one_short_utf8_sizes() {
    let full = fixture(32).to_string();
    // The limit itself occupies four decimal bytes in all three projections.
    let exact = previous(&full, 9999).unwrap().len();
    assert!((2049..=9999).contains(&exact));
    let expected = previous(&full, exact).unwrap();
    assert_eq!(expected.len(), exact);
    assert!(expected.contains(r#"é😀\n\t\"\\\u0000"#));
    assert_eq!(compact(&full, exact).unwrap(), expected);
    let short = exact - 1;
    assert_eq!(
        same_refusal(&full, short),
        format!("Project context requires {exact} output bytes but max_bytes is {short}")
    );

    let mut empty = fixture(0);
    empty["nodes"] = json!([]);
    let full = empty.to_string();
    assert_eq!(
        compact(&full, 2048).unwrap(),
        previous(&full, 2048).unwrap()
    );
}

#[test]
fn repeated_edges_count_to_the_end_without_retaining_oversized_output() {
    let full = fixture(4096);
    let mut out = Output {
        limit: 2048,
        ..Output::default()
    };
    render(&full, &mut out).unwrap();
    assert!(out.required > 100 * out.limit);
    assert!((1..=out.limit).contains(&out.peak_capacity));
    assert_eq!(out.text.capacity(), 0);
    let full = full.to_string();
    assert_eq!(
        same_refusal(&full, out.limit),
        format!(
            "Project context requires {} output bytes but max_bytes is 2048",
            out.required
        )
    );
    let limit = 1_000_000;
    assert_eq!(
        compact(&full, limit).unwrap(),
        previous(&full, limit).unwrap()
    );
}

#[test]
fn malformed_tail_still_wins_after_output_overflow() {
    for pointer in ["/edges/127", "/budget", ""] {
        let mut full = fixture(128);
        let key = match pointer {
            "/edges/127" => "expression",
            "/budget" => "used_depth",
            _ => "frontier",
        };
        full.pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key)
            .unwrap();
        let mut out = Output {
            limit: 2048,
            ..Output::default()
        };
        assert!(render(&full, &mut out).is_err());
        assert!(out.required > out.limit);
        assert!(out.text.is_empty());
        assert_eq!(
            same_refusal(&full.to_string(), out.limit),
            invalid_projection()[0].message.as_ref()
        );
    }
}

#[test]
fn authenticated_calculator_directory_and_manifest_match_previous_projection() {
    use super::super::super::{cli::project::resolve_positional, options::context_options};
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|root| root.join("examples/calculator-project"))
        .find(|path| path.join("semaprax.toml").is_file())
        .expect("calculator fixture in the root and toolchain CLI crates");
    let manifest = directory.join("semaprax.toml");
    let args = [
        "context",
        "project",
        "calculator.add",
        "--direction",
        "both",
        "--depth",
        "1",
        "--max-bytes",
        "2048",
        "--max-nodes",
        "16",
    ]
    .map(str::to_owned);
    let options = context_options(&args).unwrap();
    let query = project_context_options(&options).unwrap();
    let full = project::with_authenticated_project(&manifest, |snapshot| {
        snapshot.semantic_context(
            workspace_analysis::WorkspaceAnalysisTargetKind::Declaration,
            "calculator.add",
            query,
        )
    })
    .unwrap();
    let expected = previous(&full, 2048).unwrap();
    assert_eq!(
        reconstruct(&super::compact_indexed(&full, 2048).unwrap()),
        expected
    );
    for path in [directory, manifest] {
        let selected = resolve_positional(path);
        let actual = project(
            &selected,
            "calculator.add",
            &args[3..],
            &options,
            None,
            super::Projection::Standard,
            |errors| panic!("{errors:?}"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(actual, expected);
        // context_dispatch adds the single CLI newline outside this budget.
        assert!(!actual.contains('\n'));
    }
}

// Resolve references only through the emitted rows, without access to the
// source index. Rebuild the entire v1 line, including exact field order.
fn reconstruct(indexed: &str) -> String {
    let v2: Value = serde_json::from_str(indexed).unwrap();
    assert_eq!(v2["schema"], "semaprax.project-agent-context.v2");
    let pair = |endpoint: &Value| {
        if let Some(position) = endpoint.as_u64() {
            let node = v2["nodes"]
                .as_array()
                .unwrap()
                .get(position as usize)
                .unwrap();
            json!([node[0], node[3]])
        } else {
            assert_eq!(endpoint.as_array().unwrap().len(), 2);
            endpoint.clone()
        }
    };
    let edges: Vec<_> = v2["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            assert_eq!(edge.as_array().unwrap().len(), 5);
            let caller = pair(&edge[1]);
            let target = pair(&edge[2]);
            json!([edge[0], caller[0], target[0], caller[1], target[1], edge[3], edge[4]])
        })
        .collect();
    indexed
        .replacen("semaprax.project-agent-context.v2", SCHEMA_V1, 1)
        .replacen(
            &format!("\"edges\":{}", v2["edges"]),
            &format!("\"edges\":{}", Value::Array(edges)),
            1,
        )
}

#[test]
fn indexed_edges_keep_first_exact_pair_pathless_nodes_and_missing_endpoints() {
    let mut full = fixture(3);
    let node = full["nodes"][0].clone();
    let mut alternate = node.clone();
    alternate["path"] = json!("elsewhere.spx");
    let mut capability = node.clone();
    capability["kind"] = json!("capability");
    capability["id"] = json!("other");
    capability["path"] = Value::Null;
    full["nodes"] = json!([capability, alternate, node, node]);
    full["budget"]["used_nodes"] = json!(4);
    full["edges"][1]["caller_path"] = json!("elsewhere.spx");
    full["edges"][1]["target"] = node["id"].clone();
    full["edges"][1]["target_path"] = node["path"].clone();
    full["edges"][2]["caller_path"] = json!("unknown/é😀\"\\.spx");
    full["edges"][2]["target"] = json!("different");
    full["edges"][2]["target_path"] = node["path"].clone();
    let source = full.to_string();
    let line = super::compact_indexed(&source, 4096).unwrap();
    assert_eq!(line, super::compact_indexed(&source, 4096).unwrap());
    assert_eq!(reconstruct(&line), previous(&source, 4096).unwrap());
    let indexed: Value = serde_json::from_str(&line).unwrap();
    let edges = &indexed["edges"];
    assert_eq!(edges[0][1], 2);
    assert_eq!(edges[0][2], json!(["other", "src/lib.spx"]));
    assert_eq!(edges[1][1], 1);
    assert_eq!(edges[1][2], 2);
    assert_eq!(
        edges[2][1],
        json!(["self", full["edges"][2]["caller_path"]])
    );
    assert_eq!(edges[2][2], json!(["different", node["path"]]));
    let empty = fixture(0).to_string();
    assert_eq!(
        reconstruct(&super::compact_indexed(&empty, 2048).unwrap()),
        previous(&empty, 2048).unwrap()
    );
}

#[test]
fn indexed_projection_charges_exact_utf8_bytes_and_counts_after_overflow() {
    let full = fixture(64).to_string();
    let generous = super::compact_indexed(&full, 9999).unwrap();
    assert_eq!(reconstruct(&generous), previous(&full, 9999).unwrap());
    let exact = generous.len();
    assert!((2049..=9999).contains(&exact));
    let line = super::compact_indexed(&full, exact).unwrap();
    assert_eq!(line.len(), exact);
    assert_eq!(line, generous.replacen(",9999,", &format!(",{exact},"), 1));
    assert!(compact(&full, exact).is_err());
    let short = exact - 1;
    let errors = super::compact_indexed(&full, short).unwrap_err();
    assert_eq!(errors[0].code, "SPX-G004");
    assert_eq!(
        errors[0].message,
        format!("Project context requires {exact} output bytes but max_bytes is {short}")
    );
}

#[test]
fn indexed_projection_refuses_malformed_nodes_and_late_edges() {
    for pointer in [
        "/nodes/0/id",
        "/nodes/0/path",
        "/edges/127/target",
        "/edges/127/caller_path",
        "/edges/127",
    ] {
        let mut full = fixture(128);
        *full.pointer_mut(pointer).unwrap() = json!(123);
        let errors = super::compact_indexed(&full.to_string(), 2048).unwrap_err();
        assert_eq!(
            errors[0].message,
            invalid_projection()[0].message,
            "{pointer}"
        );
    }
    let mut full = fixture(128);
    full["edges"][127]
        .as_object_mut()
        .unwrap()
        .remove("expression")
        .unwrap();
    let errors = super::compact_indexed(&full.to_string(), 2048).unwrap_err();
    assert_eq!(errors[0].code, "SPX-G004");
    assert_eq!(errors[0].message, invalid_projection()[0].message);
}
