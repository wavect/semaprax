//! Declaration dependency transport evidence, authored and intentionally unrun.
use crate::image_project::ProjectFixture;
use crate::image_rpc::call;
use crate::image_rpc::frame;
use crate::image_rpc::payload;
use semaprax::image_transport::{ImageHostCapability, ImageSession, VNextPolicy, VNextSession};
use serde_json::{json, Value};

const TARGET: &str = "calculator.add";

fn bound(session: &mut VNextSession, method: &str, mut params: Value) -> Value {
    params["image_revision"] = json!(session.image_revision());
    call(session, method, params)
}

#[test]
fn readonly_chunks_reassemble_the_exact_independent_library_report() {
    let fixture = ProjectFixture::calculator();
    let before = fixture.calculator_bytes();
    let mut session = fixture.vnext_session(VNextPolicy::default());
    let image = fixture.semantic_image();
    assert_eq!(session.image_revision(), image.image_digest());
    let expected = image
        .declaration_dependencies(image.image_digest(), TARGET)
        .unwrap();
    let mut actual = String::new();
    let mut offset = 0usize;
    loop {
        let response = bound(
            &mut session,
            "image/dependencies",
            json!({"target":TARGET,"offset":offset,"chunk_bytes":1024}),
        );
        assert_eq!(response["result"]["image_revision"], image.image_digest());
        let chunk = payload(response);
        assert_eq!(
            chunk["schema"],
            "semaprax.image-declaration-dependencies-chunk.v1"
        );
        assert_eq!(
            chunk["report_schema"],
            "semaprax.image-declaration-dependencies.v1"
        );
        assert_eq!(chunk["target"], TARGET);
        assert_eq!(chunk["image_revision"], image.image_digest());
        assert_eq!(chunk["source_authority"], false);
        assert_eq!(chunk["offset"], offset);
        assert_eq!(chunk["total_bytes"], expected.len());
        let text = chunk["chunk"].as_str().unwrap();
        assert!(text.len() <= 1024);
        actual.push_str(text);
        match chunk["next_offset"].as_u64() {
            Some(next) => {
                assert_eq!(next as usize, actual.len());
                assert!(next as usize > offset);
                offset = next as usize;
            }
            None => break,
        }
    }
    assert_eq!(actual.as_bytes(), expected.as_bytes());
    let eof = payload(bound(
        &mut session,
        "image/dependencies",
        json!({"target":TARGET,"offset":actual.len()}),
    ));
    assert_eq!(eof["chunk"], "");
    assert!(eof["next_offset"].is_null());
    assert_eq!(
        bound(&mut session, "candidate/open", json!({}))["error"]["code"],
        -32601
    );
    session.finish().unwrap();
    assert_eq!(fixture.calculator_bytes(), before);
}

#[test]
fn stale_unknown_and_invalid_offsets_leave_sources_and_readability_unchanged() {
    let fixture = ProjectFixture::calculator();
    let before = fixture.calculator_bytes();
    let mut session = fixture.vnext_session(VNextPolicy::default());
    let original = bound(&mut session, "image/dependencies", json!({"target":TARGET}));
    payload(original.clone());
    let stale = call(
        &mut session,
        "image/dependencies",
        json!({"image_revision":format!("sha256:{}","0".repeat(64)),"target":TARGET}),
    );
    assert_eq!(stale["error"]["code"], -32000);
    assert!(stale["error"]["message"]
        .as_str()
        .unwrap()
        .contains("SPX-G282"));
    for params in [
        json!({"target":"unknown.declaration"}),
        json!({"target":TARGET,"offset":8*1024*1024}),
    ] {
        assert_eq!(
            bound(&mut session, "image/dependencies", params)["error"]["code"],
            -32000
        );
    }
    for params in [
        json!({"target":TARGET,"offset":8*1024*1024+1}),
        json!({"target":TARGET,"chunk_bytes":1023}),
        json!({"target":TARGET,"chunk_bytes":65537}),
        json!({"target":TARGET,"unexpected":true}),
    ] {
        assert_eq!(
            bound(&mut session, "image/dependencies", params)["error"]["code"],
            -32602
        );
    }
    assert_eq!(
        bound(&mut session, "image/dependencies", json!({"target":TARGET})),
        original
    );
    session.finish().unwrap();
    assert_eq!(fixture.calculator_bytes(), before);
}

#[test]
fn older_profiles_do_not_acquire_the_v5_dependency_method() {
    let fixture = ProjectFixture::calculator();
    for capability in [
        ImageHostCapability::ReadOnly,
        ImageHostCapability::CandidateOnly,
        ImageHostCapability::TestEnabled,
        ImageHostCapability::CandidateDiagnostics,
        ImageHostCapability::DiagnosticTests,
    ] {
        let mut session = ImageSession::open(&fixture.manifest(), capability).unwrap();
        let request = frame(
            1,
            "image/dependencies",
            json!({"image_revision":session.image_revision(),"target":TARGET}),
        );
        let response: Value =
            serde_json::from_slice(&session.handle_frame(&request).unwrap()).unwrap();
        assert_eq!(response["error"]["code"], -32601);
    }
}

#[test]
fn batched_dependency_reads_match_sequential_bytes_order_and_whitelist() {
    let fixture = ProjectFixture::calculator();
    let before = fixture.calculator_bytes();
    let mut sequential = fixture.vnext_session(VNextPolicy::default());
    let mut parallel = fixture.vnext_session(VNextPolicy::default());
    let revision = parallel.image_revision();
    let requests = [
        frame(
            8,
            "image/dependencies",
            json!({"image_revision":revision,"target":TARGET,"chunk_bytes":1024}),
        ),
        frame(
            2,
            "image/dependencies",
            json!({"image_revision":revision,"target":"calculator.subtract"}),
        ),
        frame(
            9,
            "image/dependencies",
            json!({"image_revision":revision,"target":TARGET}),
        ),
        frame(
            1,
            "image/dependencies",
            json!({"image_revision":revision,"target":"unknown.declaration"}),
        ),
        frame(5, "workspace/open", json!({})),
    ];
    let expected = requests
        .iter()
        .map(|request| sequential.handle_frame(request))
        .collect::<Vec<_>>();
    let refs = requests.iter().map(Vec::as_slice).collect::<Vec<_>>();
    for workers in [1, 2, 4] {
        let actual = parallel.handle_read_batch(&refs, workers).unwrap();
        assert_eq!(actual, expected);
        for (response, id) in actual.iter().zip([8, 2, 9, 1, 5]) {
            let decoded: Value = serde_json::from_slice(response.as_ref().unwrap()).unwrap();
            assert_eq!(decoded["id"], id);
        }
    }
    assert!(parallel
        .parallel_read_methods()
        .contains(&"image/dependencies"));
    for method in [
        "candidate/open",
        "candidate/build",
        "candidate/commit",
        "workspace/refresh",
        "hole/recovery-restore",
    ] {
        assert!(!parallel.parallel_read_methods().contains(&method));
        let request = frame(1, method, json!({}));
        let responses = parallel
            .handle_read_batch(&[request.as_slice()], 1)
            .unwrap();
        let response: Value = serde_json::from_slice(responses[0].as_ref().unwrap()).unwrap();
        assert_eq!(response["error"]["code"], -32601);
    }
    parallel.finish().unwrap();
    assert_eq!(fixture.calculator_bytes(), before);
}

#[test]
fn live_source_drift_rejects_dependency_reads_without_rewriting_inputs() {
    let fixture = ProjectFixture::calculator();
    let mut session = fixture.vnext_session(VNextPolicy::default());
    payload(bound(
        &mut session,
        "image/dependencies",
        json!({"target":TARGET}),
    ));
    let path = fixture.path().join("src/app.spx");
    let mut changed = std::fs::read(&path).unwrap();
    changed.extend_from_slice(b"\n// external edit after image retention\n");
    std::fs::write(&path, changed).unwrap();
    let before = fixture.calculator_bytes();
    assert!(
        bound(&mut session, "image/dependencies", json!({"target":TARGET}))
            .get("error")
            .is_some()
    );
    let request = frame(
        1,
        "image/dependencies",
        json!({"image_revision":session.image_revision(),"target":TARGET}),
    );
    assert!(session.handle_read_batch(&[request.as_slice()], 1).is_err());
    assert_eq!(fixture.calculator_bytes(), before);
}
