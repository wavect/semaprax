//! Read-only candidate merge preview transport: authored tests, unrun.
use crate::image_project::ProjectFixture;
use crate::image_rpc::payload;
use crate::image_rpc::{bound as call, bound_frame as frame};
use crate::replace_body as changed;
use crate::retained_candidates as inventory;
use semaprax::image_transport::{ImageHostCapability, ImageSession, VNextPolicy, VNextSession};
use semaprax::project::ProjectCandidate;
use serde_json::{json, Value};

fn params(left: &ProjectCandidate, right: &ProjectCandidate) -> Value {
    json!({"candidate_revision":left.candidate_digest(),"other_candidate_revision":right.candidate_digest()})
}

#[test]
fn sequential_and_bounded_parallel_previews_match_library_bytes_without_registering_either_result()
{
    let fixture = ProjectFixture::calculator();
    let disk = fixture.calculator_bytes();
    let base = fixture.open_candidate();
    let left = changed(&base, "calculator.add", 17);
    let right = changed(&base, "calculator.subtract", 23);
    let left_bytes = left.to_json().to_owned();
    let right_bytes = right.to_json().to_owned();
    let expected: Value = serde_json::from_str(
        &left
            .merge_preview(left.candidate_digest(), &right, right.candidate_digest())
            .unwrap(),
    )
    .unwrap();
    let reverse: Value = serde_json::from_str(
        &right
            .merge_preview(right.candidate_digest(), &left, left.candidate_digest())
            .unwrap(),
    )
    .unwrap();
    let mut sequential = fixture.session_with_candidates(&[&left, &right]);
    let mut parallel = fixture.session_with_candidates(&[&left, &right]);
    let before = inventory(&mut parallel, base.base_revision().project_revision());
    assert_eq!(before.as_array().unwrap().len(), 2);
    let image = parallel.image_revision().to_owned();
    assert_eq!(image, sequential.image_revision());
    let requests = [
        frame(
            &parallel,
            9,
            "candidate/merge-preview",
            params(&left, &right),
        ),
        frame(
            &parallel,
            4,
            "candidate/merge-preview",
            params(&right, &left),
        ),
        frame(
            &parallel,
            7,
            "candidate/query",
            json!({"candidate_revision":left.candidate_digest(),"chunk_bytes":1024}),
        ),
        frame(
            &parallel,
            6,
            "candidate/query",
            json!({"candidate_revision":right.candidate_digest(),"chunk_bytes":1024}),
        ),
    ];
    let ordinary = requests
        .iter()
        .map(|request| sequential.handle_frame(request))
        .collect::<Vec<_>>();
    let decoded = ordinary
        .iter()
        .map(|response| serde_json::from_slice::<Value>(response.as_ref().unwrap()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(payload(decoded[0].clone()), expected);
    assert_eq!(payload(decoded[1].clone()), reverse);
    let refs = requests.iter().map(Vec::as_slice).collect::<Vec<_>>();
    for workers in [1, 2, 4] {
        assert_eq!(
            parallel.handle_read_batch(&refs, workers).unwrap(),
            ordinary
        );
    }
    assert_eq!(parallel.image_revision(), image);
    for direction in ["left_then_right", "right_then_left"] {
        assert_eq!(expected[direction]["status"], "accepted");
        let selected = expected[direction]["result_candidate_revision"]
            .as_str()
            .unwrap();
        assert_ne!(selected, left.candidate_digest());
        assert_ne!(selected, right.candidate_digest());
        let unknown = call(
            &mut parallel,
            "candidate/query",
            json!({"candidate_revision":selected}),
        );
        assert!(unknown["error"]["message"]
            .as_str()
            .unwrap()
            .contains("SPX-G224"));
    }
    let after = inventory(&mut parallel, base.base_revision().project_revision());
    assert_eq!(after, before);
    assert_eq!(left.to_json(), left_bytes);
    assert_eq!(right.to_json(), right_bytes);
    assert_eq!(fixture.calculator_bytes(), disk);
    sequential.finish().unwrap();
    parallel.finish().unwrap();
}

#[test]
fn candidate_grant_selects_closed_readonly_schema_and_clients_but_old_protocols_do_not_gain_the_route(
) {
    let fixture = ProjectFixture::calculator();
    let mut readonly = VNextSession::open(&fixture.manifest(), VNextPolicy::default()).unwrap();
    assert_eq!(
        call(&mut readonly, "candidate/merge-preview", json!({}))["error"]["code"],
        -32601
    );
    let readonly_bundle = payload(call(&mut readonly, "protocol/schemas", json!({})));
    assert!(!readonly_bundle["documents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["$id"] == "urn:semaprax.project-candidate-merge-preview.v1"));
    for capability in [
        ImageHostCapability::ReadOnly,
        ImageHostCapability::CandidateOnly,
        ImageHostCapability::TestEnabled,
        ImageHostCapability::CandidateDiagnostics,
    ] {
        let mut old = ImageSession::open(&fixture.manifest(), capability).unwrap();
        let request = json!({"jsonrpc":"2.0","id":1,"method":"candidate/merge-preview","params":{"image_revision":old.image_revision()}}).to_string();
        let response: Value =
            serde_json::from_slice(&old.handle_frame(request.as_bytes()).unwrap()).unwrap();
        assert_eq!(response["error"]["code"], -32601);
    }
    let mut session = fixture.session_with_candidates(&[]);
    let bundle = payload(call(&mut session, "protocol/schemas", json!({})));
    let method = bundle["methods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["method"] == "candidate/merge-preview")
        .unwrap();
    assert_eq!(method["query"], true);
    assert_eq!(method["capability"], "candidate_prepare");
    let request = &method["request_schema"]["properties"]["params"];
    assert_eq!(request["additionalProperties"], false);
    assert_eq!(request["properties"].as_object().unwrap().len(), 3);
    for key in [
        "image_revision",
        "candidate_revision",
        "other_candidate_revision",
    ] {
        assert!(request["required"]
            .as_array()
            .unwrap()
            .contains(&json!(key)));
    }
    assert!(session
        .parallel_read_methods()
        .contains(&"candidate/merge-preview"));
    let document = bundle["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["$id"] == "urn:semaprax.project-candidate-merge-preview.v1")
        .unwrap();
    assert_eq!(document["additionalProperties"], false);
    assert_eq!(document["properties"]["source_authority"]["const"], false);
    assert_eq!(document["properties"]["candidate_retained"]["const"], false);
    assert!(document["required"]
        .as_array()
        .unwrap()
        .contains(&json!("same_source")));
    for language in ["typescript", "python", "rust"] {
        let client = payload(call(
            &mut session,
            "protocol/client",
            json!({"language":language}),
        ));
        let source = client["source"].as_str().unwrap();
        assert!(source.contains("candidate/merge-preview"));
        assert!(source.contains("CandidateMergePreviewPayload"));
        assert!(source.contains("decode_request_candidate_merge_preview_typed"));
        assert_eq!(client["io"], false);
    }
}

#[test]
fn malformed_and_unknown_parent_requests_match_sequential_errors_and_do_not_relax_worker_bounds() {
    let fixture = ProjectFixture::calculator();
    let disk = fixture.calculator_bytes();
    let base = fixture.open_candidate();
    let left = changed(&base, "calculator.add", 17);
    let right = changed(&base, "calculator.subtract", 23);
    let mut sequential = fixture.session_with_candidates(&[&left, &right]);
    let mut parallel = fixture.session_with_candidates(&[&left, &right]);
    let unknown = format!("sha256:{}", "0".repeat(64));
    let requests = [
        frame(
            &parallel,
            1,
            "candidate/merge-preview",
            json!({"candidate_revision":unknown,"other_candidate_revision":right.candidate_digest()}),
        ),
        frame(
            &parallel,
            2,
            "candidate/merge-preview",
            json!({"candidate_revision":left.candidate_digest()}),
        ),
        frame(
            &parallel,
            3,
            "candidate/merge-preview",
            json!({"candidate_revision":left.candidate_digest(),"other_candidate_revision":right.candidate_digest(),"commit":true}),
        ),
    ];
    let ordinary = requests
        .iter()
        .map(|request| sequential.handle_frame(request))
        .collect::<Vec<_>>();
    let refs = requests.iter().map(Vec::as_slice).collect::<Vec<_>>();
    assert_eq!(parallel.handle_read_batch(&refs, 2).unwrap(), ordinary);
    let errors = ordinary
        .iter()
        .map(|row| serde_json::from_slice::<Value>(row.as_ref().unwrap()).unwrap())
        .collect::<Vec<_>>();
    assert!(errors[0]["error"]["message"]
        .as_str()
        .unwrap()
        .contains("SPX-G224"));
    assert_eq!(errors[1]["error"]["code"], -32602);
    assert_eq!(errors[2]["error"]["code"], -32602);
    for workers in [0, 5] {
        let errors = parallel.handle_read_batch(&refs, workers).err().unwrap();
        assert!(errors.iter().any(|error| error.code == "SPX-G294"));
    }
    let too_many = vec![requests[0].as_slice(); 17];
    assert!(parallel
        .handle_read_batch(&too_many, 1)
        .err()
        .unwrap()
        .iter()
        .any(|error| error.code == "SPX-G294"));
    let mut stale: Value = serde_json::from_slice(&frame(
        &parallel,
        4,
        "candidate/merge-preview",
        params(&left, &right),
    ))
    .unwrap();
    stale["params"]["image_revision"] = json!(unknown);
    let response: Value =
        serde_json::from_slice(&parallel.handle_frame(stale.to_string().as_bytes()).unwrap())
            .unwrap();
    assert!(response["error"]["message"]
        .as_str()
        .unwrap()
        .contains("SPX-G282"));
    assert_eq!(fixture.calculator_bytes(), disk);
}

#[test]
fn source_drift_prevents_preview_output_in_sequential_and_parallel_paths() {
    let fixture = ProjectFixture::calculator();
    let base = fixture.open_candidate();
    let left = changed(&base, "calculator.add", 17);
    let right = changed(&base, "calculator.subtract", 23);
    let mut sequential = fixture.session_with_candidates(&[&left, &right]);
    let mut parallel = fixture.session_with_candidates(&[&left, &right]);
    let request = frame(
        &parallel,
        1,
        "candidate/merge-preview",
        params(&left, &right),
    );
    let path = fixture.path().join("src/app.spx");
    let old = std::fs::read_to_string(&path).unwrap();
    let changed = old.replace("multiply(6, 7)", "multiply(6, 8)");
    assert_ne!(changed, old);
    std::fs::write(path, changed).unwrap();
    let disk = fixture.calculator_bytes();
    let response: Value =
        serde_json::from_slice(&sequential.handle_frame(&request).unwrap()).unwrap();
    assert!(response.get("error").is_some());
    assert!(response.get("result").is_none());
    assert!(parallel
        .handle_read_batch(&[request.as_slice()], 2)
        .is_err());
    assert_eq!(fixture.calculator_bytes(), disk);
}
