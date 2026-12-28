//! Compiler-owned explorer projection regressions.
use crate::image_project::ProjectFixture;
use crate::image_project::CALCULATOR_FILES as FILES;
use crate::image_rpc::call;
use crate::image_rpc::payload;
use semaprax::image_transport::{VNextPolicy, VNextSession};
use semaprax::project::{
    ExplorerMode, ExplorerPageOptions, ExplorerQuery, ExplorerSide, ExplorerView, ProjectCandidate,
    SemanticChange,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

fn inventory<'a>(summary: &'a Value, view: &str) -> &'a Value {
    summary["inventories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["view"] == view)
        .unwrap()
}

#[test]
fn image_overview_pages_match_the_held_library_subject() {
    let fixture = ProjectFixture::calculator();
    let image = fixture.semantic_image();
    let expected: Value = serde_json::from_str(
        &image
            .explorer_summary(
                image.image_digest(),
                ExplorerMode::Overview,
                None,
                ExplorerQuery::default(),
            )
            .unwrap(),
    )
    .unwrap();
    let mut session = VNextSession::open(&fixture.manifest(), VNextPolicy::default()).unwrap();
    let image_revision = session.image_revision().to_owned();
    let actual = payload(call(
        &mut session,
        "image/explorer-summary",
        json!({"image_revision":image_revision,"mode":"overview"}),
    ));
    assert_eq!(actual, expected);
    assert_eq!(actual["source_authority"], false);
    for view in ExplorerView::ALL {
        let handle = actual["inventories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["view"] == view.name())
            .unwrap()["handle"]
            .as_str()
            .unwrap();
        let page = payload(call(
            &mut session,
            "image/explorer-page",
            json!({"image_revision":image_revision,"mode":"overview","view":view.name(),"handle":handle}),
        ));
        let expected: Value = serde_json::from_str(
            &image
                .explorer_page(
                    image.image_digest(),
                    ExplorerMode::Overview,
                    None,
                    ExplorerQuery::default(),
                    view,
                    handle,
                    None,
                    ExplorerPageOptions::default(),
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(page, expected);
        if view == ExplorerView::Declarations {
            let declaration = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == "calculator.add")
                .unwrap();
            let source = &declaration["source_reference"];
            assert_eq!(source["path"], "src/core.spx");
            assert!(source["source_revision"]
                .as_str()
                .unwrap()
                .starts_with("sha256:"));
            assert!(source["source_digest"]
                .as_str()
                .unwrap()
                .starts_with("sha256:"));
            assert!(source["span"]["start"].as_u64().is_some());
            let start = source["span"]["start"].as_u64().unwrap();
            let end = source["span"]["end"].as_u64().unwrap();
            assert!(end > start);
        }
    }
    session.finish().unwrap();
}

#[test]
fn context_and_impact_show_the_relations_of_their_reports() {
    let fixture = ProjectFixture::calculator();
    let image = fixture.semantic_image();
    let target = Some("calculator.add");
    let query = ExplorerQuery::default();
    for mode in [ExplorerMode::Context, ExplorerMode::Impact] {
        let summary: Value = serde_json::from_str(
            &image
                .explorer_summary(image.image_digest(), mode, target, query)
                .unwrap(),
        )
        .unwrap();
        let relations = inventory(&summary, "relations");
        let page: Value = serde_json::from_str(
            &image
                .explorer_page(
                    image.image_digest(),
                    mode,
                    target,
                    query,
                    ExplorerView::Relations,
                    relations["handle"].as_str().unwrap(),
                    None,
                    ExplorerPageOptions::default(),
                )
                .unwrap(),
        )
        .unwrap();
        let rows = page["items"].as_array().unwrap();
        assert_eq!(relations["total_items"], rows.len());
        // The app imports the target from another source.
        assert!(
            rows.iter().any(|row| {
                row["family"] == "function_import"
                    && row["provenance"]["caller"] == "calculator.app"
                    && row["provenance"]["target"] == "calculator.add"
                    && row["to"].as_str().unwrap().ends_with(":calculator.add")
            }),
            "{page}"
        );
    }
}

#[test]
fn explorer_rejects_wrong_handles_and_overview_targets() {
    let fixture = ProjectFixture::calculator();
    let mut session = VNextSession::open(&fixture.manifest(), VNextPolicy::default()).unwrap();
    let image_revision = session.image_revision().to_owned();
    let summary = payload(call(
        &mut session,
        "image/explorer-summary",
        json!({"image_revision":image_revision,"mode":"overview"}),
    ));
    let handle = summary["inventories"][0]["handle"].as_str().unwrap();
    let wrong = call(
        &mut session,
        "image/explorer-page",
        json!({"image_revision":image_revision,"mode":"overview","view":"modules","handle":format!("{handle}x")}),
    );
    assert!(wrong.get("error").is_some());
    let target = call(
        &mut session,
        "image/explorer-summary",
        json!({"image_revision":image_revision,"mode":"overview","target":"calculator.add"}),
    );
    assert!(target.get("error").is_some());
    for mode in ["context", "impact"] {
        let missing = call(
            &mut session,
            "image/explorer-summary",
            json!({
                "image_revision":image_revision,"mode":mode,"target":"calculator.absent"
            }),
        );
        assert_eq!(
            missing["error"]["data"]["diagnostics"][0]["code"], "SPX-G177",
            "{missing}"
        );
    }
    let unknown = call(
        &mut session,
        "image/explorer-summary",
        json!({
            "image_revision":image_revision,"mode":"overview","unexpected":true
        }),
    );
    assert_eq!(unknown["error"]["code"], -32602, "{unknown}");
    session.finish().unwrap();
}

#[test]
fn candidate_explorer_binds_side_handle_cursor_and_rejects_source_drift() {
    let fixture = ProjectFixture::calculator();
    let disk = FILES
        .iter()
        .map(|path| {
            (
                path.to_string(),
                std::fs::read(fixture.path().join(path)).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let mut session = VNextSession::open(
        &fixture.manifest(),
        VNextPolicy {
            candidate_prepare: true,
            ..VNextPolicy::default()
        },
    )
    .unwrap();
    let image_revision = session.image_revision().to_owned();
    let root = payload(call(
        &mut session,
        "candidate/open",
        json!({"image_revision":image_revision}),
    ));
    let intent = json!({
        "kind":"replace_function_body",
        "target":"calculator.add",
        "body":{"kind":"place","name":"left"}
    });
    let candidate = payload(call(
        &mut session,
        "candidate/apply-intent",
        json!({"image_revision":image_revision,"candidate_revision":root["candidate_revision"],"intent":intent}),
    ));
    let candidate_revision = candidate["candidate_revision"].as_str().unwrap();
    let query = json!({
        "image_revision":image_revision,
        "candidate_revision":candidate_revision,
        "mode":"context",
        "target":"calculator.add",
        "direction":"both",
        "depth":1,
        "max_nodes":256,
        "analysis_max_bytes":262144
    });
    let mut base_params = query.clone();
    base_params["side"] = json!("base");
    let base_summary = payload(call(
        &mut session,
        "candidate/explorer-summary",
        base_params,
    ));
    let mut candidate_params = query.clone();
    candidate_params["side"] = json!("candidate");
    let candidate_summary = payload(call(
        &mut session,
        "candidate/explorer-summary",
        candidate_params,
    ));
    assert_eq!(base_summary["subject"]["side"], "base");
    assert_eq!(candidate_summary["subject"]["side"], "candidate");
    let context_handle = inventory(&base_summary, "declarations")["handle"]
        .as_str()
        .unwrap();
    let context_page = json!({
        "image_revision":image_revision,"candidate_revision":candidate_revision,
        "side":"base","mode":"context","target":"calculator.add",
        "view":"declarations","handle":context_handle
    });
    let mut foreign_target = context_page.clone();
    foreign_target["target"] = json!("calculator.subtract");
    assert_eq!(
        call(&mut session, "candidate/explorer-page", foreign_target)["error"]["data"]
            ["diagnostics"][0]["code"],
        "SPX-G327"
    );
    let mut foreign_candidate = context_page;
    foreign_candidate["candidate_revision"] = root["candidate_revision"].clone();
    assert!(
        call(&mut session, "candidate/explorer-page", foreign_candidate)
            .get("error")
            .is_some()
    );
    let overview = json!({
        "image_revision":image_revision,
        "candidate_revision":candidate_revision,
        "side":"base",
        "mode":"overview",
        "direction":"both",
        "depth":1,
        "max_nodes":256,
        "analysis_max_bytes":262144
    });
    let overview_summary = payload(call(&mut session, "candidate/explorer-summary", overview));
    let inventory = overview_summary["inventories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["view"] == "declarations")
        .unwrap();
    let handle = inventory["handle"].as_str().unwrap();
    let page_params = json!({
        "image_revision":image_revision,
        "candidate_revision":candidate_revision,
        "side":"base",
        "mode":"overview",
        "direction":"both",
        "depth":1,
        "max_nodes":256,
        "analysis_max_bytes":262144,
        "view":"declarations",
        "handle":handle,
        "page_size":1,
        "max_bytes":65536
    });
    let first = payload(call(
        &mut session,
        "candidate/explorer-page",
        page_params.clone(),
    ));
    let cursor = first["next_cursor"]
        .as_str()
        .expect("overview page has a continuation");
    let mut wrong_side = page_params.clone();
    wrong_side["side"] = json!("candidate");
    assert!(call(&mut session, "candidate/explorer-page", wrong_side)
        .get("error")
        .is_some());
    let mut wrong_cursor = page_params;
    wrong_cursor["cursor"] = json!(format!("{cursor}x"));
    assert!(call(&mut session, "candidate/explorer-page", wrong_cursor)
        .get("error")
        .is_some());

    let source = fixture.path().join("src/core.spx");
    let text = std::fs::read(&source).unwrap();
    let mut changed = text.clone();
    changed.extend_from_slice(b"\n// external editor change\n");
    std::fs::write(&source, changed).unwrap();
    let drifted = std::fs::read(&source).unwrap();
    let mut stale_params = query;
    stale_params["side"] = json!("base");
    let stale = call(&mut session, "candidate/explorer-summary", stale_params);
    assert!(stale.get("error").is_some());
    let still_stale = call(
        &mut session,
        "image/explorer-summary",
        json!({
            "image_revision":image_revision,"mode":"overview"
        }),
    );
    assert!(still_stale.get("error").is_some());
    assert_eq!(session.image_revision(), image_revision);
    assert!(session.finish().is_err());
    assert_eq!(std::fs::read(&source).unwrap(), drifted);
    for (path, bytes) in disk {
        if path != "src/core.spx" {
            assert_eq!(std::fs::read(fixture.path().join(path)).unwrap(), bytes);
        }
    }
}

#[test]
fn deleted_declaration_keeps_base_context_and_impact_but_is_absent_on_candidate_side() {
    let fixture = ProjectFixture::calculator();
    let source = fixture.path().join("src/core.spx");
    let mut bytes = std::fs::read(&source).unwrap();
    let original = b"    left + right\n";
    let at = bytes
        .windows(original.len())
        .position(|part| part == original)
        .unwrap();
    bytes.splice(
        at..at + original.len(),
        b"    explorer_unused(left) + right\n".iter().copied(),
    );
    let insertion = b"@id(\"calculator.explorer-unused\")\nfn explorer_unused(value: i64) -> i64\n{\n    value\n}\n\n";
    let before_add = b"@id(\"calculator.add\")";
    let at = bytes
        .windows(before_add.len())
        .position(|part| part == before_add)
        .unwrap();
    bytes.splice(at..at, insertion.iter().copied());
    std::fs::write(&source, bytes).unwrap();
    let mut session = VNextSession::open(
        &fixture.manifest(),
        VNextPolicy {
            candidate_prepare: true,
            ..VNextPolicy::default()
        },
    )
    .unwrap();
    let image_revision = session.image_revision().to_owned();
    let root = payload(call(
        &mut session,
        "candidate/open",
        json!({"image_revision":image_revision}),
    ));
    let still_consumed = call(
        &mut session,
        "candidate/apply-intent",
        json!({
            "image_revision":image_revision,
            "candidate_revision":root["candidate_revision"],
            "intent":{"kind":"delete_declaration","target":"calculator.explorer-unused"}
        }),
    );
    assert_eq!(
        still_consumed["error"]["data"]["diagnostics"][0]["code"], "SPX-T203",
        "{still_consumed}"
    );
    let severed = payload(call(
        &mut session,
        "candidate/apply-intent",
        json!({
            "image_revision":image_revision,
            "candidate_revision":root["candidate_revision"],
            "intent":{"kind":"replace_function_body","target":"calculator.add","body":{"kind":"place","name":"left"}}
        }),
    ));
    let delete = json!({"kind":"delete_declaration","target":"calculator.explorer-unused"});
    let deleted = payload(call(
        &mut session,
        "candidate/apply-intent",
        json!({
            "image_revision":image_revision,
            "candidate_revision":severed["candidate_revision"],
            "intent":delete
        }),
    ));
    let candidate_revision = deleted["candidate_revision"].as_str().unwrap();
    // Follow the same-module edge to add and the callers that import add.
    // The default one-hop query stops before those callers.
    for mode in ["context", "impact"] {
        let base = payload(call(
            &mut session,
            "candidate/explorer-summary",
            json!({
                "image_revision":image_revision,
                "candidate_revision":candidate_revision,
                "side":"base","mode":mode,"depth":4,"target":"calculator.explorer-unused"
            }),
        ));
        assert_eq!(base["subject"]["side"], "base");
        assert_eq!(base["coverage"]["complete_within_query"], true);
        let declarations = base["inventories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["view"] == "declarations")
            .unwrap();
        assert!(declarations["total_items"].as_u64().unwrap() >= 2);
        let candidate = call(
            &mut session,
            "candidate/explorer-summary",
            json!({
                "image_revision":image_revision,
                "candidate_revision":candidate_revision,
                "side":"candidate","mode":mode,"depth":4,"target":"calculator.explorer-unused"
            }),
        );
        assert_eq!(
            candidate["error"]["data"]["diagnostics"][0]["code"], "SPX-G177",
            "{candidate}"
        );
    }
    session.finish().unwrap();
}

#[test]
fn deletion_rejects_exported_declaration_without_changing_candidate() {
    let fixture = ProjectFixture::calculator();
    let mut session = VNextSession::open(
        &fixture.manifest(),
        VNextPolicy {
            candidate_prepare: true,
            ..VNextPolicy::default()
        },
    )
    .unwrap();
    let image_revision = session.image_revision().to_owned();
    let root = payload(call(
        &mut session,
        "candidate/open",
        json!({"image_revision":image_revision}),
    ));
    let rejected = call(
        &mut session,
        "candidate/apply-intent",
        json!({
            "image_revision":image_revision,
            "candidate_revision":root["candidate_revision"],
            "intent":{"kind":"delete_declaration","target":"calculator.add"}
        }),
    );
    assert!(rejected.get("error").is_some());
    assert_eq!(
        rejected["error"]["data"]["diagnostics"][0]["code"], "SPX-G225",
        "{rejected}"
    );
    session.finish().unwrap();
}

#[test]
fn candidate_context_and_impact_pages_equal_the_exact_core_subject() {
    let fixture = ProjectFixture::calculator();
    let image = fixture.semantic_image();
    let opened = ProjectCandidate::open(
        Arc::clone(image.revision()),
        image.revision().project_revision(),
    )
    .unwrap();
    let change = SemanticChange::new(opened.revision().project_revision(), &json!({
        "kind":"replace_function_body","target":"calculator.add","body":{"kind":"place","name":"left"}
    })).unwrap();
    let candidate = opened.apply(opened.candidate_digest(), &change).unwrap();
    let mut session = VNextSession::open(
        &fixture.manifest(),
        VNextPolicy {
            candidate_prepare: true,
            ..VNextPolicy::default()
        },
    )
    .unwrap();
    let image_revision = session.image_revision().to_owned();
    let root = payload(call(
        &mut session,
        "candidate/open",
        json!({"image_revision":image_revision}),
    ));
    let applied = payload(call(
        &mut session,
        "candidate/apply-intent",
        json!({
            "image_revision":image_revision,"candidate_revision":root["candidate_revision"],
            "intent":{"kind":"replace_function_body","target":"calculator.add","body":{"kind":"place","name":"left"}}
        }),
    ));
    assert_eq!(applied["candidate_revision"], candidate.candidate_digest());
    for (side, side_name) in [
        (ExplorerSide::Base, "base"),
        (ExplorerSide::Candidate, "candidate"),
    ] {
        for (mode, mode_name) in [
            (ExplorerMode::Context, "context"),
            (ExplorerMode::Impact, "impact"),
        ] {
            let params = json!({"image_revision":image_revision,"candidate_revision":candidate.candidate_digest(),
                "side":side_name,"mode":mode_name,"target":"calculator.add"});
            let actual = payload(call(
                &mut session,
                "candidate/explorer-summary",
                params.clone(),
            ));
            let expected: Value = serde_json::from_str(
                &candidate
                    .explorer_summary(
                        candidate.candidate_digest(),
                        side,
                        mode,
                        Some("calculator.add"),
                        ExplorerQuery::default(),
                    )
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(actual, expected);
            for view in ExplorerView::ALL {
                let handle = inventory(&actual, view.name())["handle"].as_str().unwrap();
                let page_params = json!({"image_revision":image_revision,"candidate_revision":candidate.candidate_digest(),
                    "side":side_name,"mode":mode_name,"target":"calculator.add","view":view.name(),"handle":handle});
                let actual_page =
                    payload(call(&mut session, "candidate/explorer-page", page_params));
                let expected_page: Value = serde_json::from_str(
                    &candidate
                        .explorer_page(
                            candidate.candidate_digest(),
                            side,
                            mode,
                            Some("calculator.add"),
                            ExplorerQuery::default(),
                            view,
                            handle,
                            None,
                            ExplorerPageOptions::default(),
                        )
                        .unwrap(),
                )
                .unwrap();
                assert_eq!(actual_page, expected_page);
            }
        }
    }
    session.finish().unwrap();
}

#[test]
fn readonly_explorer_discovery_and_schema_do_not_grant_candidate_authority() {
    let fixture = ProjectFixture::calculator();
    let mut readonly = VNextSession::open(&fixture.manifest(), VNextPolicy::default()).unwrap();
    let image_revision = readonly.image_revision().to_owned();
    let capabilities = payload(call(&mut readonly, "protocol/capabilities", json!({})));
    let methods = capabilities["methods"].as_array().unwrap();
    for name in ["image/explorer-summary", "image/explorer-page"] {
        assert!(methods.contains(&json!(name)));
    }
    for name in [
        "candidate/explorer-summary",
        "candidate/explorer-page",
        "candidate/open",
        "candidate/test",
        "candidate/commit",
    ] {
        assert!(!methods.contains(&json!(name)));
        assert_eq!(
            call(
                &mut readonly,
                name,
                json!({"image_revision":image_revision})
            )["error"]["code"],
            -32601
        );
    }
    let schemas = payload(call(&mut readonly, "protocol/schemas", json!({})));
    let descriptors = schemas["methods"].as_array().unwrap();
    for name in ["image/explorer-summary", "image/explorer-page"] {
        let method = descriptors
            .iter()
            .find(|row| row["method"] == name)
            .unwrap();
        assert_eq!(method["capability"], "semantic_read");
        assert_eq!(method["query"], true);
        assert_eq!(
            method["request_schema"]["properties"]["params"]["additionalProperties"],
            false
        );
        assert_eq!(
            method["success_response_schema"]["properties"]["result"]["properties"]["payload"]
                ["$ref"],
            "urn:semaprax.explorer-view.v1"
        );
    }
    for name in ["candidate/explorer-summary", "candidate/explorer-page"] {
        assert!(!descriptors.iter().any(|row| row["method"] == name));
    }
    let overview = payload(call(
        &mut readonly,
        "image/explorer-summary",
        json!({
            "image_revision":image_revision,"mode":"overview"
        }),
    ));
    assert_eq!(overview["schema"], "semaprax.explorer-view.v1");
    assert_eq!(overview["subject"]["side"], "current");
    assert_eq!(overview["source_authority"], false);
    assert_eq!(overview["execution"], false);
    assert_eq!(overview["publication_authority"], false);
    readonly.finish().unwrap();
}

#[test]
fn explorer_pages_reconstruct_inventory_and_bind_view_query_options_and_subject() {
    let fixture = ProjectFixture::calculator();
    let mut session = VNextSession::open(&fixture.manifest(), VNextPolicy::default()).unwrap();
    let image_revision = session.image_revision().to_owned();
    let summary = payload(call(
        &mut session,
        "image/explorer-summary",
        json!({
            "image_revision":image_revision,"mode":"overview"
        }),
    ));
    let handle = inventory(&summary, "declarations")["handle"]
        .as_str()
        .unwrap();
    let total = inventory(&summary, "declarations")["total_items"]
        .as_u64()
        .unwrap() as usize;
    assert!(total > 1);
    let base = json!({"image_revision":image_revision,"mode":"overview", "view":"declarations",
        "handle":handle,"page_size":1,"max_bytes":65536});
    let mut cursor: Option<String> = None;
    let mut seen_cursors = HashSet::new();
    let mut rows = Vec::new();
    let mut first_cursor = None;
    loop {
        let mut params = base.clone();
        if let Some(value) = &cursor {
            params["cursor"] = json!(value);
        }
        let page = payload(call(&mut session, "image/explorer-page", params));
        assert_eq!(page["offset"].as_u64().unwrap() as usize, rows.len());
        assert_eq!(page["total_items"].as_u64().unwrap() as usize, total);
        rows.extend(page["items"].as_array().unwrap().iter().cloned());
        let next = page["next_cursor"].as_str().map(str::to_owned);
        if first_cursor.is_none() {
            first_cursor = next.clone();
        }
        match next {
            Some(value) => {
                assert!(
                    seen_cursors.insert(value.clone()),
                    "pagination must advance"
                );
                cursor = Some(value);
            }
            None => break,
        }
    }
    assert_eq!(rows.len(), total);
    let full = payload(call(
        &mut session,
        "image/explorer-page",
        json!({
            "image_revision":image_revision,"mode":"overview","view":"declarations", "handle":handle,
            "page_size":128,"max_bytes":524288
        }),
    ));
    assert_eq!(full["items"], json!(rows));
    let too_small = call(
        &mut session,
        "image/explorer-page",
        json!({
            "image_revision":image_revision,"mode":"overview","view":"declarations", "handle":handle,
            "page_size":128,"max_bytes":1024
        }),
    );
    assert_eq!(
        too_small["error"]["data"]["diagnostics"][0]["code"], "SPX-G328",
        "{too_small}"
    );
    let mut wrong_view = base.clone();
    wrong_view["view"] = json!("relations");
    assert_eq!(
        call(&mut session, "image/explorer-page", wrong_view)["error"]["data"]["diagnostics"][0]
            ["code"],
        "SPX-G327"
    );
    let mut wrong_query = base.clone();
    wrong_query["depth"] = json!(2);
    assert_eq!(
        call(&mut session, "image/explorer-page", wrong_query)["error"]["data"]["diagnostics"][0]
            ["code"],
        "SPX-G327"
    );
    let cursor = first_cursor.unwrap();
    let mut altered_options = base.clone();
    altered_options["cursor"] = json!(cursor.clone());
    altered_options["page_size"] = json!(2);
    assert_eq!(
        call(&mut session, "image/explorer-page", altered_options)["error"]["data"]["diagnostics"]
            [0]["code"],
        "SPX-G327"
    );
    let mut out_of_range = base.clone();
    out_of_range["cursor"] = json!(format!(
        "{}:{}",
        total + 1,
        cursor.split_once(':').unwrap().1
    ));
    assert_eq!(
        call(&mut session, "image/explorer-page", out_of_range)["error"]["data"]["diagnostics"][0]
            ["code"],
        "SPX-G327"
    );
    let foreign = ProjectFixture::calculator();
    let foreign_source = foreign.path().join("src/core.spx");
    let mut bytes = std::fs::read(&foreign_source).unwrap();
    let original = b"    left + right\n";
    let at = bytes
        .windows(original.len())
        .position(|part| part == original)
        .unwrap();
    bytes.splice(
        at..at + original.len(),
        b"    left - right\n".iter().copied(),
    );
    std::fs::write(&foreign_source, bytes).unwrap();
    let mut other = VNextSession::open(&foreign.manifest(), VNextPolicy::default()).unwrap();
    let other_revision = other.image_revision().to_owned();
    let foreign_result = call(
        &mut other,
        "image/explorer-page",
        json!({
            "image_revision":other_revision,"mode":"overview","view":"declarations","handle":handle
        }),
    );
    assert_eq!(
        foreign_result["error"]["data"]["diagnostics"][0]["code"],
        "SPX-G327"
    );
    other.finish().unwrap();
    session.finish().unwrap();
}

#[test]
fn overview_preserves_automatic_type_member_and_parallel_call_identities() {
    let fixture = ProjectFixture::calculator();
    let core = fixture.path().join("src/core.spx");
    let mut source = std::fs::read_to_string(&core).unwrap();
    source.push_str("\nrecord Point { @id(\"calculator.point.x\") x: i64, }\n@id(\"calculator.choice\") variant Choice { @id(\"calculator.choice.one\") One { @id(\"calculator.choice.one.flag\") flag: bool, }, @id(\"calculator.choice.none\") None, }\nfn helper() -> i64 { 1 }\n");
    let program = semaprax::parse(&source, "src/core.spx").unwrap();
    std::fs::write(&core, semaprax::format::canonical(&program)).unwrap();
    let app = fixture.path().join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap();
    let source = source.replace(
        "add(multiply(6, 7), subtract(divide(4, 2), 2))",
        "add(add(1, 2), subtract(divide(4, 2), 2))",
    );
    let program = semaprax::parse(&source, "src/app.spx").unwrap();
    std::fs::write(&app, semaprax::format::canonical(&program)).unwrap();
    let mut session = VNextSession::open(&fixture.manifest(), VNextPolicy::default()).unwrap();
    let image_revision = session.image_revision().to_owned();
    let summary = payload(call(
        &mut session,
        "image/explorer-summary",
        json!({"image_revision":image_revision,"mode":"overview"}),
    ));
    let declarations = payload(call(
        &mut session,
        "image/explorer-page",
        json!({
            "image_revision":image_revision,"mode":"overview","view":"declarations",
            "handle":inventory(&summary,"declarations")["handle"],"page_size":128,"max_bytes":524288
        }),
    ));
    let rows = declarations["items"].as_array().unwrap();
    let automatic = rows
        .iter()
        .find(|row| row["display_name"] == "helper")
        .unwrap();
    assert_eq!(automatic["identity_origin"], "automatic");
    assert!(automatic["source_reference"]["span"]["end"]
        .as_u64()
        .is_some());
    for id in [
        "calculator.point.x",
        "calculator.choice",
        "calculator.choice.one",
        "calculator.choice.one.flag",
        "calculator.choice.none",
    ] {
        let row = rows.iter().find(|row| row["id"] == id).unwrap();
        assert_eq!(row["identity_origin"], "explicit");
        assert!(
            row["source_reference"]["span"]["end"].as_u64().is_some(),
            "{row}"
        );
    }
    let relations = payload(call(
        &mut session,
        "image/explorer-page",
        json!({
            "image_revision":image_revision,"mode":"overview","view":"relations",
            "handle":inventory(&summary,"relations")["handle"],"page_size":128,"max_bytes":524288
        }),
    ));
    let calls = relations["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| {
            row["family"] == "call"
                && row["provenance"]["caller"] == "calculator.app.main"
                && row["provenance"]["target"] == "calculator.add"
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    assert_ne!(calls[0]["site_id"], calls[1]["site_id"]);
    session.finish().unwrap();
}

#[test]
fn overview_keeps_same_display_names_distinct_by_explicit_identity() {
    let fixture = ProjectFixture::calculator();
    for (path, id) in [
        ("src/core.spx", "calculator.core.same"),
        ("src/tests.spx", "calculator.tests.same"),
    ] {
        let source = fixture.path().join(path);
        let mut bytes = std::fs::read(&source).unwrap();
        bytes.extend_from_slice(
            format!("\n@id(\"{id}\")\nfn same(value: i64) -> i64\n{{\n    value\n}}\n").as_bytes(),
        );
        std::fs::write(source, bytes).unwrap();
    }
    let mut session = VNextSession::open(&fixture.manifest(), VNextPolicy::default()).unwrap();
    let image_revision = session.image_revision().to_owned();
    let summary = payload(call(
        &mut session,
        "image/explorer-summary",
        json!({
            "image_revision":image_revision,"mode":"overview"
        }),
    ));
    let handle = inventory(&summary, "declarations")["handle"]
        .as_str()
        .unwrap();
    let page = payload(call(
        &mut session,
        "image/explorer-page",
        json!({
            "image_revision":image_revision,"mode":"overview","view":"declarations","handle":handle,
            "page_size":128,"max_bytes":524288
        }),
    ));
    let same = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["display_name"] == "same")
        .collect::<Vec<_>>();
    assert_eq!(same.len(), 2);
    assert_eq!(same[0]["identity_origin"], "explicit");
    assert_eq!(same[1]["identity_origin"], "explicit");
    assert_ne!(same[0]["id"], same[1]["id"]);
    assert_ne!(same[0]["node_key"], same[1]["node_key"]);
    assert_ne!(same[0]["module"], same[1]["module"]);
    session.finish().unwrap();
}

#[test]
fn overview_keeps_capability_as_a_non_file_node() {
    let fixture = ProjectFixture::calculator();
    std::fs::write(fixture.manifest(), "schema = \"semaprax.project.v4\"\nname = \"explorer-cap\"\nversion = \"0.1.0\"\nprofile = \"useful-data-command.v1\"\nentry = \"explorer_cap.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nweb_exports = [\"explorer-cap.command\"]\ncommand = \"explorer-cap.command\"\ncapabilities = [\"process.stdout.write\"]\ntests = [\"explorer_cap.tests\"]\n").unwrap();
    for (path, text) in [
        ("src/app.spx", "module explorer_cap.app; permit { process.stdout.write } @id(\"explorer-cap.command\") fn command(input: borrow Slice<u8>) -> bool { byte_len(input) == byte_len(input) } @id(\"explorer-cap.app.main\") fn main() -> i64 { 0 }"),
        ("src/tests.spx", "module explorer_cap.tests; @id(\"explorer-cap.tests.main\") fn main() -> i64 { 0 }"),
    ] {
        let program = semaprax::parse(text, path).unwrap();
        std::fs::write(fixture.path().join(path), semaprax::format::canonical(&program)).unwrap();
    }
    let mut session = VNextSession::open(&fixture.manifest(), VNextPolicy::default()).unwrap();
    let image_revision = session.image_revision().to_owned();
    let summary = payload(call(
        &mut session,
        "image/explorer-summary",
        json!({
            "image_revision":image_revision,"mode":"overview"
        }),
    ));
    let page = payload(call(
        &mut session,
        "image/explorer-page",
        json!({
            "image_revision":image_revision,"mode":"overview",
            "view":"declarations","handle":inventory(&summary,"declarations")["handle"]
        }),
    ));
    assert!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == "process.stdout.write"
                && row["source_reference"]["kind"] == "non_file_node"),
        "{page}"
    );
    session.finish().unwrap();
}

#[test]
fn explicit_identity_aligns_across_rename_and_move_while_side_keys_differ() {
    let fixture = ProjectFixture::calculator();
    let source = fixture.path().join("src/core.spx");
    let text = format!("{}\n@id(\"calculator.explorer-helper\") fn explorer_helper(value: i64) -> i64 {{ value }}\n", std::fs::read_to_string(&source).unwrap());
    let program = semaprax::parse(&text, "src/core.spx").unwrap();
    std::fs::write(&source, semaprax::format::canonical(&program)).unwrap();
    let image = fixture.semantic_image();
    let opened = ProjectCandidate::open(
        Arc::clone(image.revision()),
        image.revision().project_revision(),
    )
    .unwrap();
    let rename = SemanticChange::new(opened.revision().project_revision(), &json!({
        "kind":"rename_declaration","target":"calculator.explorer-helper","name":"renamed_helper"
    })).unwrap();
    let renamed = opened.apply(opened.candidate_digest(), &rename).unwrap();
    let movement = SemanticChange::new(renamed.revision().project_revision(), &json!({
        "kind":"move_declaration","target":"calculator.explorer-helper","destination":"calculator.app.main"
    })).unwrap();
    let moved = renamed
        .apply(renamed.candidate_digest(), &movement)
        .unwrap();
    let row = |side| {
        let summary: Value = serde_json::from_str(
            &moved
                .explorer_summary(
                    moved.candidate_digest(),
                    side,
                    ExplorerMode::Overview,
                    None,
                    ExplorerQuery::default(),
                )
                .unwrap(),
        )
        .unwrap();
        let handle = inventory(&summary, "declarations")["handle"]
            .as_str()
            .unwrap();
        let page: Value = serde_json::from_str(
            &moved
                .explorer_page(
                    moved.candidate_digest(),
                    side,
                    ExplorerMode::Overview,
                    None,
                    ExplorerQuery::default(),
                    ExplorerView::Declarations,
                    handle,
                    None,
                    ExplorerPageOptions::new(128, 524288).unwrap(),
                )
                .unwrap(),
        )
        .unwrap();
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "calculator.explorer-helper")
            .unwrap()
            .clone()
    };
    let base = row(ExplorerSide::Base);
    let candidate = row(ExplorerSide::Candidate);
    assert_eq!(base["identity_origin"], "explicit");
    assert_eq!(candidate["identity_origin"], "explicit");
    assert_eq!(base["display_name"], "explorer_helper");
    assert_eq!(candidate["display_name"], "renamed_helper");
    assert_eq!(base["path"], "src/core.spx");
    assert_eq!(candidate["path"], "src/app.spx");
    assert_ne!(base["node_key"], candidate["node_key"]);
}
