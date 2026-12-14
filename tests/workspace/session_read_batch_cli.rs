//! Host-selected batching through the workspace CLI.
use crate::session_fixture::{policy, rows, Fixture};
use serde_json::{json, Value};

fn capabilities() -> Value {
    json!({"jsonrpc":"2.0","id":"caps","method":"protocol/capabilities","params":{}})
}

#[test]
fn startup_workers_enable_ordered_ndjson_batch_without_request_elevation() {
    let fixture = Fixture::new();
    let mut sequential = fixture.session();
    let revision = sequential.image_revision().to_owned();
    let inner = json!({"jsonrpc":"2.0","id":"inner","method":"workspace/open","params":{}});
    let encoded = format!("{inner}\n");
    let expected = String::from_utf8(sequential.handle_frame(encoded.as_bytes()).unwrap()).unwrap();
    let batch = json!({"jsonrpc":"2.0","id":"batch","method":"workspace/read-batch",
        "params":{"image_revision":revision,"batch":{"frames":[encoded, "", "{"]}}});
    let mut override_workers = batch.clone();
    override_workers["params"]["workers"] = json!(4);
    for workers in [1, 4] {
        let mut selected = policy(7);
        selected["read_batch_workers"] = json!(workers);
        let output = rows(fixture.run_frames(
            &selected,
            &[capabilities(), batch.clone(), override_workers.clone()],
        ));
        assert_eq!(output.len(), 3);
        assert!(output[0]["result"]["payload"]["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("parallel_read")));
        assert_eq!(output[0]["result"]["payload"]["source_authority"], false);
        let result = &output[1]["result"]["payload"];
        assert_eq!(result["schema"], "semaprax.image-read-batch.v1");
        assert_eq!(result["source_authority"], false);
        assert_eq!(result["responses"].as_array().unwrap().len(), 3);
        assert_eq!(result["responses"][0], expected);
        assert!(result["responses"][1].is_null());
        let malformed: Value =
            serde_json::from_str(result["responses"][2].as_str().unwrap()).unwrap();
        assert_eq!(malformed["error"]["code"], -32700);
        assert_eq!(output[2]["error"]["code"], -32602);
    }
}

#[test]
fn null_selection_preserves_older_discovery_and_batch_is_unavailable() {
    let fixture = Fixture::new();
    let revision = fixture.session().image_revision().to_owned();
    let batch = json!({"jsonrpc":"2.0","id":2,"method":"workspace/read-batch",
        "params":{"image_revision":revision,"batch":{"frames":["{}"]}}});
    let expected = rows(fixture.run_frames(&policy(1), &[capabilities(), batch.clone()]));
    assert_eq!(expected[1]["error"]["code"], -32601);
    for version in 2..=7 {
        assert_eq!(
            rows(fixture.run_frames(&policy(version), &[capabilities(), batch.clone()])),
            expected
        );
    }
}

#[test]
fn closed_startup_policy_rejects_invalid_worker_shapes_and_old_version_extensions() {
    let fixture = Fixture::new();
    let mut rejected = Vec::new();
    for workers in [
        json!(0),
        json!(5),
        json!(-1),
        json!(1.5),
        json!(true),
        json!("2"),
        json!({}),
    ] {
        let mut selected = policy(7);
        selected["read_batch_workers"] = workers;
        rejected.push(selected);
    }
    let mut missing = policy(7);
    missing
        .as_object_mut()
        .unwrap()
        .remove("read_batch_workers");
    rejected.push(missing);
    for version in 1..=6 {
        let mut selected = policy(version);
        selected["read_batch_workers"] = Value::Null;
        rejected.push(selected);
    }
    for selected in rejected {
        let output = fixture.run_frames(&selected, &[]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("SPX-G280"));
    }
}
