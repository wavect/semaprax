//! Ownership review transport regressions. Authored and intentionally unrun.
use crate::image_project::ProjectFixture;
use crate::image_rpc::payload;
use semaprax::image_transport::{ImageHostCapability, ImageSession, VNextSession};
use semaprax::project::SemanticChange;
use serde_json::{json, Value};

const METHOD: &str = "candidate/ownership-delta";

fn frame(method: &str, params: Value) -> Vec<u8> {
    crate::image_rpc::frame("ownership-review", method, params)
}
fn call(session: &mut VNextSession, method: &str, params: Value) -> Value {
    crate::image_rpc::send(session, &frame(method, params))
}
fn bound(session: &mut VNextSession, method: &str, mut params: Value) -> Value {
    params["image_revision"] = json!(session.image_revision());
    call(session, method, params)
}

fn open(session: &mut VNextSession) -> String {
    payload(bound(session, "candidate/open", json!({})))["candidate_revision"]
        .as_str()
        .unwrap()
        .to_owned()
}
fn report(session: &mut VNextSession, candidate: &str) -> String {
    let mut report = String::new();
    for _ in 0..8193 {
        let chunk = payload(bound(
            session,
            METHOD,
            json!({"candidate_revision":candidate,"offset":report.len(),"chunk_bytes":1024}),
        ));
        assert_eq!(chunk["schema"], "semaprax.image-ownership-delta-chunk.v1");
        assert_eq!(
            chunk["report_schema"],
            "semaprax.project-candidate-ownership-delta.v1"
        );
        assert_eq!(chunk["image_revision"], session.image_revision());
        assert_eq!(chunk["candidate_revision"], candidate);
        assert_eq!(chunk["source_authority"], false);
        assert!(chunk.get("target").is_none());
        assert_eq!(chunk["offset"].as_u64().unwrap() as usize, report.len());
        let text = chunk["chunk"].as_str().unwrap();
        assert!(!text.is_empty() && text.len() <= 1024);
        report.push_str(text);
        if chunk["next_offset"].is_null() {
            assert_eq!(
                chunk["total_bytes"].as_u64().unwrap() as usize,
                report.len()
            );
            return report;
        }
        assert_eq!(
            chunk["next_offset"].as_u64().unwrap() as usize,
            report.len()
        );
    }
    panic!("bounded ownership report did not terminate")
}

#[test]
fn original_and_new_binding_candidates_reassemble_exact_library_reports() {
    let fixture = ProjectFixture::calculator();
    let before = fixture.calculator_bytes();
    let initial = fixture.open_candidate();
    let mut session = fixture.candidate_session(true);
    let root = open(&mut session);
    assert_eq!(root, initial.candidate_digest());
    let initial_report = initial.ownership_delta(initial.candidate_digest()).unwrap();
    assert_eq!(report(&mut session, &root), initial_report);
    let intent = json!({"kind":"replace_function_body","target":"calculator.add","body":{"kind":"let","name":"staged","value":{"kind":"place","name":"left"},"body":{"kind":"binary","op":"+","left":{"kind":"place","name":"staged"},"right":{"kind":"place","name":"right"}}}});
    let change = SemanticChange::new(initial.revision().project_revision(), &intent).unwrap();
    let changed = initial.apply(initial.candidate_digest(), &change).unwrap();
    let result = payload(bound(
        &mut session,
        "candidate/apply-intent",
        json!({"candidate_revision":root,"intent":intent}),
    ));
    let candidate = result["candidate_revision"].as_str().unwrap();
    assert_eq!(candidate, changed.candidate_digest());
    let expected = changed.ownership_delta(changed.candidate_digest()).unwrap();
    assert_eq!(report(&mut session, candidate), expected);
    assert!(expected.ends_with('\n'));
    assert_ne!(expected, initial_report);
    assert_eq!(report(&mut session, &root), initial_report);
    session.finish().unwrap();
    assert_eq!(fixture.calculator_bytes(), before);
}

#[test]
fn candidate_permission_controls_closed_discovery_and_legacy_profiles_remain_closed() {
    let fixture = ProjectFixture::calculator();
    for candidates in [false, true] {
        let mut session = fixture.candidate_session(candidates);
        let capabilities = payload(call(&mut session, "protocol/capabilities", json!({})));
        assert_eq!(
            capabilities["methods"]
                .as_array()
                .unwrap()
                .contains(&json!(METHOD)),
            candidates
        );
        assert_eq!(
            session.parallel_read_methods().contains(&METHOD),
            candidates
        );
        if !candidates {
            assert_eq!(
                call(&mut session, METHOD, json!({}))["error"]["code"],
                -32601
            );
            continue;
        }
        let candidate = open(&mut session);
        let request = frame(
            METHOD,
            json!({"image_revision":session.image_revision(),"candidate_revision":candidate,"chunk_bytes":1024}),
        );
        let sequential = session.handle_frame(&request);
        let read: Value = serde_json::from_slice(sequential.as_ref().unwrap()).unwrap();
        assert!(read.get("error").is_none(), "{read}");
        assert_eq!(read["result"]["payload"]["source_authority"], false);
        for workers in [1, 2, 4] {
            assert_eq!(
                session
                    .handle_read_batch(&[request.as_slice()], workers)
                    .unwrap(),
                vec![sequential.clone()]
            );
        }
        let schemas = payload(call(&mut session, "protocol/schemas", json!({})));
        let descriptor = schemas["methods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["method"] == METHOD)
            .unwrap();
        assert_eq!(descriptor["capability"], "candidate_prepare");
        assert_eq!(descriptor["query"], true);
        let params = &descriptor["request_schema"]["properties"]["params"];
        assert_eq!(params["additionalProperties"], false);
        assert_eq!(params["properties"].as_object().unwrap().len(), 4);
        assert!(params["properties"].get("target").is_none());
        assert_eq!(params["properties"]["offset"]["maximum"], 8 * 1024 * 1024);
        assert_eq!(params["properties"]["chunk_bytes"]["minimum"], 1024);
        assert_eq!(params["properties"]["chunk_bytes"]["maximum"], 65536);
        let chunk = schemas["documents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["$id"] == "urn:semaprax.image-ownership-delta-chunk.v1")
            .unwrap();
        assert_eq!(chunk["additionalProperties"], false);
        assert_eq!(chunk["properties"]["source_authority"]["const"], false);
        assert_eq!(
            chunk["properties"]["report_schema"]["const"],
            "semaprax.project-candidate-ownership-delta.v1"
        );
        assert!(schemas["unbundled_payload_schemas"]
            .as_array()
            .unwrap()
            .contains(&json!("urn:semaprax.project-candidate-ownership-delta.v1")));
        assert!(
            payload(call(&mut session, "protocol/instructions", json!({})))["instructions"]
                .as_str()
                .unwrap()
                .contains(METHOD)
        );
        for language in ["typescript", "python", "rust"] {
            let client = payload(call(
                &mut session,
                "protocol/client",
                json!({"language":language}),
            ));
            let source = client["source"].as_str().unwrap();
            assert!(source.contains("request_candidate_ownership_delta"));
            assert!(source.contains("decode_request_candidate_ownership_delta"));
        }
        session.finish().unwrap();
    }
    for profile in [
        ImageHostCapability::ReadOnly,
        ImageHostCapability::CandidateOnly,
        ImageHostCapability::TestEnabled,
        ImageHostCapability::CandidateDiagnostics,
        ImageHostCapability::DiagnosticTests,
    ] {
        let mut session = ImageSession::open(&fixture.manifest(), profile).unwrap();
        let rejected: Value =
            serde_json::from_slice(&session.handle_frame(&frame(METHOD, json!({}))).unwrap())
                .unwrap();
        assert_eq!(rejected["error"]["code"], -32601);
    }
}

#[test]
fn malformed_and_stale_queries_preserve_candidates_and_physical_drift_is_not_adopted() {
    let fixture = ProjectFixture::calculator();
    let before = fixture.calculator_bytes();
    let mut session = fixture.candidate_session(true);
    let candidate = open(&mut session);
    let expected = report(&mut session, &candidate);
    for extra in [
        json!({"target":"calculator.add"}),
        json!({"chunk_bytes":1023}),
        json!({"offset":-1}),
    ] {
        let mut params = json!({"candidate_revision":candidate});
        params
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert_eq!(bound(&mut session, METHOD, params)["error"]["code"], -32602);
    }
    let outside = bound(
        &mut session,
        METHOD,
        json!({"candidate_revision":candidate,"offset":expected.len()+1}),
    );
    assert!(outside["error"].to_string().contains("SPX-G328"));
    let unknown = bound(
        &mut session,
        METHOD,
        json!({"candidate_revision":format!("sha256:{}","0".repeat(64))}),
    );
    assert_eq!(unknown["error"]["code"], -32000);
    let stale = call(
        &mut session,
        METHOD,
        json!({"candidate_revision":candidate,"image_revision":format!("sha256:{}","0".repeat(64))}),
    );
    assert_eq!(stale["error"]["code"], -32000);
    assert_eq!(report(&mut session, &candidate), expected);
    assert_eq!(fixture.calculator_bytes(), before);
    let path = fixture.path().join("src/core.spx");
    let source = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{source}\n")).unwrap();
    let drifted = fixture.calculator_bytes();
    assert_eq!(
        bound(
            &mut session,
            METHOD,
            json!({"candidate_revision":candidate})
        )["error"]["code"],
        -32000
    );
    assert!(session.finish().is_err());
    assert_eq!(fixture.calculator_bytes(), drifted);
}
