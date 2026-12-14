//! Host-granted OpenAPI artifact transport regressions, authored and unrun.
use crate::image_project::ProjectFixture;
use crate::image_rpc::payload;
use semaprax::image_transport::{VNextPolicy, VNextSession};
use semaprax::project::{
    ImageArtifactKind, ProjectSemanticImage, SemanticChange, MAX_IMAGE_ARTIFACT_BUILD_BYTES,
};
use serde_json::{json, Value};
use std::sync::Arc;

fn call(session: &mut VNextSession, method: &str, params: Value) -> Value {
    crate::image_rpc::send(
        session,
        &crate::image_rpc::frame("openapi-artifacts", method, params),
    )
}
fn bound(session: &mut VNextSession, method: &str, mut params: Value) -> Value {
    params["image_revision"] = json!(session.image_revision());
    call(session, method, params)
}

fn report(session: &mut VNextSession, method: &str, candidate: &str) -> String {
    let mut result = String::new();
    for _ in 0..8193 {
        let chunk = payload(bound(
            session,
            method,
            json!({"candidate_revision":candidate,"kind":"openapi","offset":result.len(),"chunk_bytes":1024}),
        ));
        assert_eq!(chunk["kind"], "openapi");
        assert_eq!(chunk["candidate_revision"], candidate);
        assert_eq!(chunk["image_revision"], session.image_revision());
        assert_eq!(chunk["offset"], result.len());
        for field in [
            "source_authority",
            "artifact_materialization",
            "target_execution",
        ] {
            assert_eq!(chunk[field], false);
        }
        let text = chunk["chunk"].as_str().unwrap();
        assert!(!text.is_empty() && text.len() <= 1024);
        result.push_str(text);
        if chunk["next_offset"].is_null() {
            assert_eq!(chunk["total_bytes"], result.len());
            return result;
        }
        assert_eq!(chunk["next_offset"], result.len());
    }
    panic!("bounded OpenAPI artifact report did not terminate")
}

#[test]
fn build_and_delta_chunks_match_independent_source_replayed_openapi_projections() {
    let fixture = ProjectFixture::calculator();
    let disk = fixture.calculator_bytes();
    let base = fixture.open_candidate();
    let mut session = fixture.build_session(true, true);
    let root = payload(bound(&mut session, "candidate/open", json!({})))["candidate_revision"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(root, base.candidate_digest());
    let initial = ProjectSemanticImage::derive(
        Arc::clone(base.revision()),
        base.revision().project_revision(),
    )
    .unwrap();
    assert_eq!(
        report(&mut session, "candidate/build", &root),
        initial
            .artifact_projection(
                initial.image_digest(),
                ImageArtifactKind::OpenApi,
                MAX_IMAGE_ARTIFACT_BUILD_BYTES
            )
            .unwrap()
    );
    let intent = json!({"kind":"change_function_signature","target":"calculator.add","append_parameters":[{"name":"offset","type":"i64","argument":{"kind":"i64","value":0}}]});
    let changed = base
        .apply(
            base.candidate_digest(),
            &SemanticChange::new(base.revision().project_revision(), &intent).unwrap(),
        )
        .unwrap();
    let applied = payload(bound(
        &mut session,
        "candidate/apply-intent",
        json!({"candidate_revision":root,"intent":intent}),
    ));
    assert_eq!(applied["candidate_revision"], changed.candidate_digest());
    let image = ProjectSemanticImage::derive(
        Arc::clone(changed.revision()),
        changed.revision().project_revision(),
    )
    .unwrap();
    assert_eq!(
        report(&mut session, "candidate/build", changed.candidate_digest()),
        image
            .artifact_projection(
                image.image_digest(),
                ImageArtifactKind::OpenApi,
                MAX_IMAGE_ARTIFACT_BUILD_BYTES
            )
            .unwrap()
    );
    assert_eq!(
        report(
            &mut session,
            "candidate/artifact-delta",
            changed.candidate_digest()
        ),
        changed
            .artifact_delta(changed.candidate_digest(), ImageArtifactKind::OpenApi)
            .unwrap()
    );
    let old = report(&mut session, "candidate/artifact-delta", &root);
    let old: Value = serde_json::from_str(&old).unwrap();
    assert_eq!(old["comparison"]["artifact_bytes_equal"], true);
    session.finish().unwrap();
    assert_eq!(fixture.calculator_bytes(), disk);
    let mut names = std::fs::read_dir(fixture.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["semaprax.toml", "src"]);
}

#[test]
fn discovery_admits_openapi_only_through_existing_host_build_grant_and_closed_kind_enum() {
    let fixture = ProjectFixture::calculator();
    assert!(VNextSession::open(
        &fixture.manifest(),
        VNextPolicy {
            build_enabled: true,
            ..Default::default()
        }
    )
    .is_err());
    for (candidate, build) in [(false, false), (true, false), (true, true)] {
        let mut session = fixture.build_session(candidate, build);
        let capabilities = payload(call(&mut session, "protocol/capabilities", json!({})));
        for method in ["candidate/build", "candidate/artifact-delta"] {
            assert_eq!(
                capabilities["methods"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(method)),
                build
            );
            assert!(!session.parallel_read_methods().contains(&method));
            if !build {
                assert_eq!(
                    call(&mut session, method, json!({"kind":"openapi"}))["error"]["code"],
                    -32601
                );
            }
        }
        if !build {
            continue;
        }
        let schemas = payload(call(&mut session, "protocol/schemas", json!({})));
        for method in ["candidate/build", "candidate/artifact-delta"] {
            let descriptor = schemas["methods"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["method"] == method)
                .unwrap();
            assert_eq!(descriptor["capability"], "candidate_build");
            let params = &descriptor["request_schema"]["properties"]["params"];
            assert_eq!(params["additionalProperties"], false);
            assert_eq!(
                params["properties"]["kind"]["enum"],
                json!(["web", "npm", "openapi", "c"])
            );
            for absent in [
                "path",
                "max_bytes",
                "max_build_bytes",
                "build_enabled",
                "target",
            ] {
                assert!(params["properties"].get(absent).is_none());
            }
        }
        for language in ["typescript", "python", "rust"] {
            let client = payload(call(
                &mut session,
                "protocol/client",
                json!({"language":language}),
            ));
            let source = client["source"].as_str().unwrap();
            assert!(source.contains("openapi"));
            assert!(source.contains("request_candidate_build"));
            assert!(source.contains("request_candidate_artifact_delta"));
        }
        let instructions = payload(call(&mut session, "protocol/instructions", json!({})));
        assert!(instructions["instructions"]
            .as_str()
            .unwrap()
            .contains("openapi"));
    }
}

#[test]
fn stale_and_malformed_openapi_requests_preserve_candidate_and_source() {
    let fixture = ProjectFixture::calculator();
    let disk = fixture.calculator_bytes();
    let mut session = fixture.build_session(true, true);
    let root = payload(bound(&mut session, "candidate/open", json!({})))["candidate_revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let expected = report(&mut session, "candidate/build", &root);
    for method in ["candidate/build", "candidate/artifact-delta"] {
        for extra in [
            json!({"kind":"arbitrary"}),
            json!({"max_build_bytes":1024}),
            json!({"path":"/tmp/output"}),
            json!({"chunk_bytes":1023}),
        ] {
            let mut params = json!({"candidate_revision":root,"kind":"openapi"});
            params
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert_eq!(bound(&mut session, method, params)["error"]["code"], -32602);
        }
        assert_eq!(
            call(
                &mut session,
                method,
                json!({"image_revision":format!("sha256:{}","0".repeat(64)),"candidate_revision":root,"kind":"openapi"})
            )["error"]["code"],
            -32000
        );
        assert_eq!(
            bound(
                &mut session,
                method,
                json!({"candidate_revision":format!("sha256:{}","0".repeat(64)),"kind":"openapi"})
            )["error"]["code"],
            -32000
        );
    }
    assert_eq!(report(&mut session, "candidate/build", &root), expected);
    session.finish().unwrap();
    assert_eq!(fixture.calculator_bytes(), disk);
}
