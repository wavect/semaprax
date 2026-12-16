//! Shared request encoding for image sessions. Each suite controls its own
//! revision binding and host permissions, including deliberately stale inputs.
use crate::image_project::ProjectFixture;
use semaprax::image_transport::{VNextPolicy, VNextSession};
use serde_json::{json, Value};

pub(crate) fn frame(id: impl Into<Value>, method: &str, params: Value) -> Vec<u8> {
    let id = id.into();
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        .to_string()
        .into_bytes()
}

pub(crate) fn send(session: &mut VNextSession, request: &[u8]) -> Value {
    serde_json::from_slice(&session.handle_frame(request).unwrap()).unwrap()
}

pub(crate) fn call(session: &mut VNextSession, method: &str, params: Value) -> Value {
    send(session, &frame(1, method, params))
}

pub(crate) fn payload(response: Value) -> Value {
    assert!(response.get("error").is_none(), "{response}");
    response["result"]["payload"].clone()
}

impl ProjectFixture {
    pub(crate) fn candidate_session(&self, candidate_prepare: bool) -> VNextSession {
        self.vnext_session(VNextPolicy {
            candidate_prepare,
            ..Default::default()
        })
    }

    pub(crate) fn diagnostic_session(
        &self,
        candidate_prepare: bool,
        diagnostics: bool,
    ) -> VNextSession {
        self.vnext_session(VNextPolicy {
            candidate_prepare,
            diagnostics,
            ..Default::default()
        })
    }

    pub(crate) fn edit_calculator_app(&self) {
        let path = "src/app.spx";
        let original = std::fs::read_to_string(self.path().join(path)).unwrap();
        let changed = original.replace("multiply(6, 7)", "multiply(6, 8)");
        assert_ne!(original, changed);
        self.write_source(path, &changed);
    }
}

pub(crate) fn bound_frame(
    session: &VNextSession,
    id: usize,
    method: &str,
    mut params: Value,
) -> Vec<u8> {
    params["image_revision"] = json!(session.image_revision());
    frame(id, method, params)
}

pub(crate) fn bound(session: &mut VNextSession, method: &str, params: Value) -> Value {
    let request = bound_frame(session, 1, method, params);
    send(session, &request)
}

pub(crate) fn open_candidate(session: &mut VNextSession) -> String {
    payload(bound(session, "candidate/open", json!({})))["candidate_revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub(crate) fn facet_handle(summary: &Value, view: &str) -> String {
    summary["facets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|facet| facet["view"] == view)
        .unwrap()["handle"]
        .as_str()
        .unwrap()
        .to_owned()
}
