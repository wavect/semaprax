use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use semaprax::project::{
    with_authenticated_project, ProjectCandidate, ProjectFrontendSource, ProjectManifest,
    SemanticQuery, SemanticServiceIndexQuery, SemanticTransaction,
    SemanticTransactionRenameDisplayName, SemanticTransactionReplaceExpression,
    SemanticTransactionV2, SemanticWorkspaceServiceHistoryQuery,
};
use semaprax::semantic_service_mcp::{
    SemanticWorkspaceMcpSession, SEMANTIC_SERVICE_MCP_PROTOCOL_VERSION, SEMANTIC_SERVICE_MCP_SCHEMA,
};
use serde_json::{json, Value};

use crate::image_project::ProjectFixture;

fn manifest_and_sources(fixture: &ProjectFixture) -> (ProjectManifest, Vec<ProjectFrontendSource>) {
    let manifest =
        ProjectManifest::parse(&std::fs::read_to_string(fixture.manifest()).unwrap()).unwrap();
    let sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
        .iter()
        .map(|path| {
            ProjectFrontendSource::new(
                path,
                &std::fs::read_to_string(fixture.path().join(path)).unwrap(),
            )
            .unwrap()
        })
        .collect();
    (manifest, sources)
}

fn request(id: Value, method: &str, params: Value) -> Vec<u8> {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        .to_string()
        .into_bytes()
}

fn response(session: &mut SemanticWorkspaceMcpSession, value: Vec<u8>) -> Value {
    serde_json::from_slice(&session.handle_frame(&value).unwrap()).unwrap()
}

fn initialize(session: &mut SemanticWorkspaceMcpSession) {
    let initialized = response(
        session,
        request(
            json!(1),
            "initialize",
            json!({"protocolVersion":"unknown","capabilities":{},"clientInfo":{"name":"test","version":"1"}}),
        ),
    );
    assert_eq!(
        initialized["result"]["protocolVersion"],
        SEMANTIC_SERVICE_MCP_PROTOCOL_VERSION
    );
    assert!(session
        .handle_frame(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .is_none());
}

fn tool(session: &mut SemanticWorkspaceMcpSession, id: u64, name: &str, arguments: Value) -> Value {
    response(
        session,
        request(
            id.into(),
            "tools/call",
            json!({"name":name,"arguments":arguments}),
        ),
    )
}

fn inner(response: &Value) -> Value {
    serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn lifecycle_catalogue_and_tools_share_the_retained_authority_free_generation() {
    let fixture = ProjectFixture::calculator();
    let revision = with_authenticated_project(&fixture.manifest(), |snapshot| {
        Ok(snapshot.retain_revision())
    })
    .unwrap();
    let mut session = SemanticWorkspaceMcpSession::open(std::sync::Arc::clone(&revision)).unwrap();
    let before = session
        .service()
        .unwrap()
        .active_generation()
        .workspace_revision()
        .to_owned();

    let early = response(&mut session, request(json!(1), "tools/list", json!({})));
    assert_eq!(early["error"]["code"], -32000);
    initialize(&mut session);
    let listed = response(&mut session, request(json!(2), "tools/list", json!({})));
    let names = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "service__protocol",
            "workspace__status",
            "workspace__query",
            "workspace__index_query",
            "workspace__history_query",
            "workspace__validate_transaction",
            "workspace__validate_transaction_v2",
            "workspace__validate_transaction_v2_workflow",
            "workspace__patch_receipt",
            "workspace__verify_patch_receipt",
            "workspace__patch_receipt_refusal",
            "workspace__verify_patch_receipt_refusal",
            "workspace__patch_receipt_evidence_summary",
            "workspace__patch_receipt_evidence_page",
            "workspace__compare_patch_receipts",
            "workspace__compare_patch_receipt_set",
            "workspace__compact_projection",
            "workspace__refresh",
            "workspace__refresh_edits",
            "workspace__status_brief",
            "workspace__refresh_edits_brief",
            "workspace__refresh_receipt",
        ]
    );
    assert_eq!(
        SEMANTIC_SERVICE_MCP_SCHEMA,
        "semaprax.semantic-workspace-service-mcp.v1"
    );

    let protocol = inner(&tool(&mut session, 3, "service__protocol", json!({})));
    assert_eq!(protocol["result"]["authority"], false);
    let status = inner(&tool(&mut session, 4, "workspace__status", json!({})));
    assert_eq!(status["result"]["workspace_revision"], before);
    assert_eq!(status["result"]["payload"]["opened"], true);

    let compact = tool(
        &mut session,
        40,
        "workspace__compact_projection",
        json!({
            "expected_workspace_revision":&before,
            "profile":"full-graph",
            "encoding":"text",
        }),
    );
    assert_eq!(compact["result"]["isError"], false);
    let compact = inner(&compact);
    assert_eq!(compact["result"]["authority"], false);
    assert_eq!(compact["result"]["payload"]["authority"], false);
    assert_eq!(compact["result"]["payload"]["profile"], "full-graph");

    let query = SemanticQuery::symbol(&before, "calculator.add").unwrap();
    let queried = tool(
        &mut session,
        5,
        "workspace__query",
        json!({"query":query.to_json()}),
    );
    assert_eq!(queried["result"]["isError"], false);
    assert_eq!(inner(&queried)["result"]["workspace_revision"], before);

    let index_query =
        SemanticServiceIndexQuery::tests_covering_declaration(&before, "calculator.add").unwrap();
    let indexed = tool(
        &mut session,
        51,
        "workspace__index_query",
        json!({"query":index_query.to_json()}),
    );
    assert_eq!(indexed["result"]["isError"], false);
    assert_eq!(inner(&indexed)["result"]["workspace_revision"], before);

    let transaction = SemanticTransaction::rename_display_name(
        &before,
        SemanticTransactionRenameDisplayName::new("calculator.add", "add", "sum"),
    )
    .unwrap();
    let validated = tool(
        &mut session,
        52,
        "workspace__validate_transaction",
        json!({"transaction":transaction.to_json()}),
    );
    assert_eq!(validated["result"]["isError"], false);
    assert_eq!(inner(&validated)["result"]["workspace_revision"], before);

    let history_query = SemanticWorkspaceServiceHistoryQuery::new(&before, 0, 64).unwrap();
    let history = tool(
        &mut session,
        521,
        "workspace__history_query",
        json!({"query":history_query.to_json()}),
    );
    assert_eq!(history["result"]["isError"], false);
    assert_eq!(
        inner(&history)["result"]["payload"]["value"]["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let candidate = ProjectCandidate::open(
        std::sync::Arc::clone(&revision),
        revision.project_revision(),
    )
    .unwrap();
    let catalog: Value =
        serde_json::from_str(&candidate.expression_catalog("calculator.add").unwrap()).unwrap();
    let source_path = catalog["source"]["path"].as_str().unwrap();
    let source = revision
        .sources()
        .iter()
        .find(|source| source.path() == source_path)
        .unwrap()
        .source();
    let entry = catalog["expressions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| {
            let start = entry["source_span"]["start"].as_u64().unwrap() as usize;
            let end = entry["source_span"]["end"].as_u64().unwrap() as usize;
            source.get(start..end) == Some("left + right")
        })
        .unwrap();
    let expression_id = entry["expression_id"].as_str().unwrap();
    let workflow_step = SemanticTransactionV2::replace_expression(
        &before,
        SemanticTransactionReplaceExpression::new(
            "calculator.add",
            expression_id,
            "left + right",
            json!({
                "kind": "binary", "op": "-",
                "left": {"kind": "place", "name": "left"},
                "right": {"kind": "place", "name": "right"},
            }),
        ),
    )
    .unwrap();
    let validated_v2 = tool(
        &mut session,
        521,
        "workspace__validate_transaction_v2",
        json!({"transaction":workflow_step.to_json()}),
    );
    assert_eq!(validated_v2["result"]["isError"], false);
    let validated_v2 = inner(&validated_v2);
    assert_eq!(validated_v2["result"]["workspace_revision"], before);
    assert_eq!(
        validated_v2["result"]["payload"]["result"]["schema"],
        "semaprax.semantic-transaction-result.v2"
    );
    let workflow = tool(
        &mut session,
        522,
        "workspace__validate_transaction_v2_workflow",
        json!({"steps":[workflow_step.to_json()]}),
    );
    assert_eq!(workflow["result"]["isError"], false);
    assert_eq!(inner(&workflow)["result"]["workspace_revision"], before);
    assert_eq!(
        inner(&workflow)["result"]["payload"]["value"]["step_count"],
        1
    );

    let (manifest, sources) = manifest_and_sources(&fixture);
    let refreshed = tool(
        &mut session,
        53,
        "workspace__refresh",
        json!({
            "expected_workspace_revision":before,
            "manifest":manifest.to_canonical_toml(),
            "sources":sources.iter().map(|source| json!({"path":source.path(),"source":source.source()})).collect::<Vec<_>>()
        }),
    );
    assert_eq!(refreshed["result"]["isError"], false);
    assert_eq!(inner(&refreshed)["result"]["workspace_revision"], before);
    assert_eq!(
        inner(&refreshed)["result"]["payload"]["generation_reused"],
        true
    );
    assert_eq!(
        session
            .service()
            .unwrap()
            .active_generation()
            .workspace_revision(),
        before
    );

    let unknown = tool(&mut session, 6, "workspace__open", json!({}));
    assert_eq!(unknown["error"]["code"], -32602);
}

#[test]
fn real_service_mcp_cli_uses_ndjson_and_performs_no_post_startup_path_reads() {
    let fixture = ProjectFixture::calculator();
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("service")
        .arg(fixture.manifest())
        .arg("--mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let initialize = request(
        json!(1),
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"cli","version":"1"}}),
    );
    input.write_all(&initialize).unwrap();
    input.write_all(b"\n").unwrap();
    input.flush().unwrap();
    let mut first = String::new();
    output.read_line(&mut first).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&first).unwrap()["id"], 1);

    // Startup admission has ended: neither later calls nor EOF may reopen the
    // original source paths.
    std::fs::rename(fixture.path().join("src"), fixture.path().join("moved-src")).unwrap();
    for frame in [
        br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_vec(),
        request(
            json!(2),
            "tools/call",
            json!({"name":"workspace__status","arguments":{}}),
        ),
    ] {
        input.write_all(&frame).unwrap();
        input.write_all(b"\n").unwrap();
    }
    input.flush().unwrap();
    let mut second = String::new();
    output.read_line(&mut second).unwrap();
    let status: Value = serde_json::from_str(&second).unwrap();
    assert_eq!(status["id"], 2);
    assert_eq!(inner(&status)["result"]["authority"], false);
    drop(input);
    let completed = child.wait_with_output().unwrap();
    assert!(
        completed.status.success(),
        "{}",
        String::from_utf8_lossy(&completed.stderr)
    );
    assert!(completed.stderr.is_empty());
}

#[test]
fn refresh_edits_tool_is_discoverable_and_matches_full_refresh() {
    let fixture = ProjectFixture::calculator();
    let revision = with_authenticated_project(&fixture.manifest(), |snapshot| {
        Ok(snapshot.retain_revision())
    })
    .unwrap();
    let mut incremental =
        SemanticWorkspaceMcpSession::open(std::sync::Arc::clone(&revision)).unwrap();
    let mut full = SemanticWorkspaceMcpSession::open(revision).unwrap();
    initialize(&mut incremental);
    initialize(&mut full);
    let catalogue = response(
        &mut incremental,
        request(json!(20), "tools/list", json!({})),
    );
    let schema = catalogue["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "workspace__refresh_edits")
        .unwrap();
    assert_eq!(schema["inputSchema"]["additionalProperties"], false);
    assert_eq!(schema["inputSchema"]["properties"]["edits"]["minItems"], 1);
    assert_eq!(
        schema["inputSchema"]["properties"]["edits"]["maxItems"],
        256
    );
    assert_eq!(
        schema["inputSchema"]["properties"]["edits"]["items"]["additionalProperties"],
        false
    );
    assert_eq!(
        schema["inputSchema"]["properties"]["edits"]["items"]["properties"]["start"]["maximum"],
        16777216
    );
    let before = incremental
        .service()
        .unwrap()
        .active_generation()
        .workspace_revision()
        .to_owned();
    let (manifest, sources) = manifest_and_sources(&fixture);
    let app = sources
        .iter()
        .find(|source| source.path() == "src/app.spx")
        .unwrap()
        .source();
    let first = app.find("6, 7").unwrap();
    let core = sources
        .iter()
        .find(|source| source.path() == "src/core.spx")
        .unwrap()
        .source();
    let op = core.find(" + right").unwrap() + 1;
    let edits = json!([
        {"path":"src/app.spx","start":first,"end":first+1,"text":"60"},
        {"path":"src/core.spx","start":op,"end":op+1,"text":"-"},
        {"path":"src/app.spx","start":first+3,"end":first+4,"text":"8"}
    ]);
    let changed = tool(
        &mut incremental,
        21,
        "workspace__refresh_edits",
        json!({"expected_workspace_revision":before,"edits":edits}),
    );
    assert_eq!(changed["result"]["isError"], false, "{changed}");
    let changed = inner(&changed);
    let after = changed["result"]["workspace_revision"].as_str().unwrap();
    assert_ne!(after, before);
    let full_sources = sources
        .iter()
        .map(|source| {
            let updated = match source.path() {
                "src/app.spx" => source.source().replace("6, 7", "60, 8"),
                "src/core.spx" => source.source().replace("left + right", "left - right"),
                _ => source.source().to_owned(),
            };
            json!({"path":source.path(),"source":updated})
        })
        .collect::<Vec<_>>();
    let complete = tool(
        &mut full,
        22,
        "workspace__refresh",
        json!({"expected_workspace_revision":before,"manifest":manifest.to_canonical_toml(),"sources":full_sources}),
    );
    assert_eq!(complete["result"]["isError"], false, "{complete}");
    let complete = inner(&complete);
    assert_eq!(changed["result"], complete["result"]);
    assert_eq!(
        incremental
            .service()
            .unwrap()
            .active_generation()
            .workspace_revision(),
        after
    );
    let stale = tool(
        &mut incremental,
        23,
        "workspace__refresh_edits",
        json!({"expected_workspace_revision":before,"edits":edits}),
    );
    assert_eq!(stale["result"]["isError"], true);
    assert_eq!(
        inner(&stale)["error"]["data"]["diagnostics"][0]["code"],
        "SPX-G530"
    );
    assert_eq!(
        incremental
            .service()
            .unwrap()
            .active_generation()
            .workspace_revision(),
        after
    );
}

#[test]
fn refresh_edits_tool_refuses_malformed_ranges_without_changing_status() {
    let fixture = ProjectFixture::calculator();
    let revision = with_authenticated_project(&fixture.manifest(), |snapshot| {
        Ok(snapshot.retain_revision())
    })
    .unwrap();
    let mut session = SemanticWorkspaceMcpSession::open(revision).unwrap();
    initialize(&mut session);
    let before = session
        .service()
        .unwrap()
        .active_generation()
        .workspace_revision()
        .to_owned();
    let status_before = inner(&tool(&mut session, 40, "workspace__status", json!({})));
    let invalid = vec![
        json!([]),
        json!([{"path":"src/app.spx","start":-1,"end":0,"text":"x"}]),
        json!([{"path":"src/app.spx","start":0,"end":16777217,"text":"x"}]),
        json!([{"path":"src/app.spx","start":1.5,"end":2,"text":"x"}]),
        json!([{"path":"src/app.spx","start":0,"end":0,"text":"x","extra":1}]),
        json!([{"path":"src/app.spx","start":3,"end":2,"text":"x"}]),
        json!([{"path":"src/app.spx","start":0,"end":2,"text":"x"},{"path":"src/app.spx","start":1,"end":1,"text":"x"}]),
        json!([{"path":"src/app.spx","start":0,"end":0,"text":"x"},{"path":"src/app.spx","start":0,"end":0,"text":"x"}]),
    ];
    for (index, edits) in invalid.into_iter().enumerate() {
        let reply = tool(
            &mut session,
            41 + index as u64,
            "workspace__refresh_edits",
            json!({"expected_workspace_revision":before,"edits":edits}),
        );
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert_eq!(
            inner(&reply)["error"]["data"]["diagnostics"][0]["code"],
            "SPX-G548"
        );
        assert_eq!(
            session
                .service()
                .unwrap()
                .active_generation()
                .workspace_revision(),
            before
        );
    }
    let overflow = tool(
        &mut session,
        98,
        "workspace__refresh_edits",
        json!({
            "expected_workspace_revision":before,
            "edits":vec![json!({"path":"src/app.spx","start":0,"end":0,"text":""}); 257]
        }),
    );
    assert_eq!(overflow["result"]["isError"], true);
    assert_eq!(
        inner(&overflow)["error"]["data"]["diagnostics"][0]["code"],
        "SPX-G549"
    );
    let status_after = inner(&tool(&mut session, 99, "workspace__status", json!({})));
    assert_eq!(status_before["result"], status_after["result"]);
}

#[test]
fn brief_refresh_catalog_and_receipt_recover_full_result() {
    let fixture = ProjectFixture::calculator();
    let revision = with_authenticated_project(&fixture.manifest(), |snapshot| {
        Ok(snapshot.retain_revision())
    })
    .unwrap();
    let mut brief = SemanticWorkspaceMcpSession::open(std::sync::Arc::clone(&revision)).unwrap();
    let mut ordinary = SemanticWorkspaceMcpSession::open(revision).unwrap();
    initialize(&mut brief);
    initialize(&mut ordinary);
    let catalogue = response(&mut brief, request(json!(300), "tools/list", json!({})));
    let tools = catalogue["result"]["tools"].as_array().unwrap();
    let schema =
        |name: &str| tools.iter().find(|item| item["name"] == name).unwrap()["inputSchema"].clone();
    assert_eq!(
        schema("workspace__refresh_edits"),
        schema("workspace__refresh_edits_brief")
    );
    assert_eq!(
        schema("workspace__status_brief")["additionalProperties"],
        false
    );
    assert_eq!(
        schema("workspace__refresh_receipt")["required"],
        json!(["expected_workspace_revision", "receipt_digest"])
    );
    let before = brief
        .service()
        .unwrap()
        .active_generation()
        .workspace_revision()
        .to_owned();
    let initial_reply = tool(&mut brief, 301, "workspace__status_brief", json!({}));
    assert_eq!(initial_reply["result"]["isError"], false, "{initial_reply}");
    assert_eq!(
        inner(&initial_reply)["result"],
        json!({
            "schema":"semaprax.workspace-status-brief.v1", "authority":false,
            "opened":true, "workspace_revision":before, "last_receipt_digest":null
        })
    );
    let missing = tool(
        &mut brief,
        302,
        "workspace__refresh_receipt",
        json!({"expected_workspace_revision":before,"receipt_digest":format!("sha256:{}", "a".repeat(64))}),
    );
    assert_eq!(missing["result"]["isError"], true);
    assert_eq!(
        inner(&missing)["error"]["data"]["diagnostics"][0]["code"],
        "SPX-G548"
    );
    let noop = json!({"expected_workspace_revision":before,"edits":[{"path":"src/app.spx","start":0,"end":0,"text":""}]});
    let no_change = tool(
        &mut brief,
        303,
        "workspace__refresh_edits_brief",
        noop.clone(),
    );
    assert_eq!(no_change["result"]["isError"], false, "{no_change}");
    let no_change = inner(&no_change)["result"].clone();
    assert_eq!(no_change["schema"], "semaprax.workspace-refresh-brief.v1");
    assert_eq!(no_change["authority"], false);
    assert_eq!(no_change["workspace_revision"], before);
    assert_eq!(no_change["generation_reused"], true);
    assert!(no_change["receipt_digest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    let ordinary_noop = tool(&mut ordinary, 304, "workspace__refresh_edits", noop);
    assert_eq!(ordinary_noop["result"]["isError"], false, "{ordinary_noop}");
    let recovered_noop = tool(
        &mut brief,
        305,
        "workspace__refresh_receipt",
        json!({"expected_workspace_revision":before,"receipt_digest":no_change["receipt_digest"]}),
    );
    assert_eq!(
        recovered_noop["result"]["isError"], false,
        "{recovered_noop}"
    );
    assert_eq!(
        inner(&recovered_noop)["result"],
        inner(&ordinary_noop)["result"]
    );
    let (_, sources) = manifest_and_sources(&fixture);
    let app = sources
        .iter()
        .find(|source| source.path() == "src/app.spx")
        .unwrap()
        .source();
    let at = app.find("multiply(6, 7)").unwrap() + "multiply(6, ".len();
    let edit = json!({"expected_workspace_revision":before,"edits":[{"path":"src/app.spx","start":at,"end":at+1,"text":"8"}]});
    let concise = tool(
        &mut brief,
        306,
        "workspace__refresh_edits_brief",
        edit.clone(),
    );
    assert_eq!(concise["result"]["isError"], false, "{concise}");
    let concise = inner(&concise)["result"].clone();
    assert_eq!(concise["schema"], "semaprax.workspace-refresh-brief.v1");
    assert_eq!(concise["authority"], false);
    assert_eq!(concise["generation_reused"], false);
    let after = concise["workspace_revision"].as_str().unwrap();
    assert_ne!(after, before);
    let full = tool(&mut ordinary, 307, "workspace__refresh_edits", edit);
    assert_eq!(full["result"]["isError"], false, "{full}");
    let receipt = tool(
        &mut brief,
        308,
        "workspace__refresh_receipt",
        json!({"expected_workspace_revision":after,"receipt_digest":concise["receipt_digest"]}),
    );
    assert_eq!(receipt["result"]["isError"], false, "{receipt}");
    assert_eq!(inner(&receipt)["result"], inner(&full)["result"]);
    let status = inner(&tool(&mut brief, 309, "workspace__status_brief", json!({})));
    assert_eq!(status["result"]["workspace_revision"], after);
    assert_eq!(
        status["result"]["last_receipt_digest"],
        concise["receipt_digest"]
    );
    for (id, selector, expected) in [
        (
            310,
            json!({"expected_workspace_revision":before,"receipt_digest":concise["receipt_digest"]}),
            "SPX-G530",
        ),
        (
            311,
            json!({"expected_workspace_revision":after,"receipt_digest":"bad"}),
            "SPX-G548",
        ),
        (
            312,
            json!({"expected_workspace_revision":after,"receipt_digest":format!("sha256:{}", "f".repeat(64))}),
            "SPX-G548",
        ),
        (
            313,
            json!({"expected_workspace_revision":after,"receipt_digest":no_change["receipt_digest"]}),
            "SPX-G548",
        ),
        (
            314,
            json!({"expected_workspace_revision":after}),
            "SPX-G548",
        ),
    ] {
        let failed = tool(&mut brief, id, "workspace__refresh_receipt", selector);
        assert_eq!(failed["result"]["isError"], true, "{failed}");
        assert_eq!(
            inner(&failed)["error"]["data"]["diagnostics"][0]["code"],
            expected
        );
        assert_eq!(
            brief
                .service()
                .unwrap()
                .active_generation()
                .workspace_revision(),
            after
        );
    }
}

#[test]
fn edit_only_capability_limits_discovery_and_dispatch_for_this_session() {
    let fixture = ProjectFixture::calculator();
    let revision = fixture.revision();
    let mut session = SemanticWorkspaceMcpSession::open(std::sync::Arc::clone(&revision)).unwrap();
    let initialize_request = |experimental: Value| {
        request(
            json!(1),
            "initialize",
            json!({
                "protocolVersion": SEMANTIC_SERVICE_MCP_PROTOCOL_VERSION,
                "clientInfo":{"name":"editor","version":"1"},
                "capabilities":{"experimental":experimental}
            }),
        )
    };
    let ready = br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    for malformed in [
        json!({}),
        json!({"only":1}),
        json!({"only":false}),
        json!({"only":true,"extra":false}),
        json!(null),
    ] {
        let reply = response(
            &mut session,
            initialize_request(json!({"semaprax.edit-tools.v1":malformed})),
        );
        assert_eq!(reply["error"]["code"], -32602);
    }
    let selection = json!({"semaprax.edit-tools.v1":{"only":true}});
    let accepted = response(&mut session, initialize_request(selection.clone()));
    assert_eq!(
        accepted["result"]["capabilities"]["experimental"],
        selection
    );
    assert_eq!(
        tool(&mut session, 2, "workspace__status_brief", json!({}))["error"]["code"],
        -32000
    );
    assert!(session.handle_frame(ready).is_none());
    let refused = response(&mut session, initialize_request(json!({})));
    assert_eq!(refused["error"]["code"], -32000);
    let list = request(json!(3), "tools/list", json!({}));
    let catalog = response(&mut session, list.clone());
    let tools = catalog["result"]["tools"].as_array().unwrap();
    let mut ordinary = SemanticWorkspaceMcpSession::open(revision).unwrap();
    let other = response(
        &mut ordinary,
        initialize_request(json!({"example.other":{"only":true}})),
    );
    assert!(other["result"]["capabilities"]
        .get("experimental")
        .is_none());
    assert!(ordinary.handle_frame(ready).is_none());
    let default = response(&mut ordinary, list);
    let all = default["result"]["tools"].as_array().unwrap();
    assert!(all.len() > 3);
    assert_eq!(tools.as_slice(), &all[all.len() - 3..]);
    for hidden in &all[..all.len() - 3] {
        let denied = tool(&mut session, 4, hidden["name"].as_str().unwrap(), json!({}));
        assert_eq!(denied["error"]["code"], -32602);
    }
    let status = inner(&tool(&mut session, 5, "workspace__status_brief", json!({})));
    let revision = &status["result"]["workspace_revision"];
    let args = json!({"expected_workspace_revision":revision,"edits":[{"path":"src/app.spx","start":0,"end":0,"text":""}]});
    let ack = inner(&tool(
        &mut session,
        6,
        "workspace__refresh_edits_brief",
        args.clone(),
    ));
    assert_eq!(ack["result"]["generation_reused"], true);
    let read = inner(&tool(
        &mut session,
        7,
        "workspace__refresh_receipt",
        json!({
            "expected_workspace_revision":revision,"receipt_digest":ack["result"]["receipt_digest"]
        }),
    ));
    let full = inner(&tool(&mut ordinary, 8, "workspace__refresh_edits", args));
    assert_eq!(read["result"], full["result"]);
    assert_eq!(read["result"]["authority"], false);
}
