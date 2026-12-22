//! Retain only the most recent full reply. The digest includes the wire LF.
use semaprax::audit_capsule::sha256_digest;
use serde::Deserialize;
use serde_json::{json, Value};

const SCHEMA: &str = "semaprax.project-overlay-brief.v1";
const FETCH: &str = "semaprax.project-overlay-evidence.v1";

pub(super) struct Evidence {
    frame: usize,
    digest: String,
    raw: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Readback {
    schema: String,
    frame: usize,
    digest: String,
}

fn counts(work: &Value) -> Value {
    json!({"modules_parsed":work["modules_parsed"],"modules_reused":work["modules_reused"],
        "modules_resolved":work["modules_resolved"],"checked_HIR_reused":work["checked_HIR_reused"]})
}

pub(super) fn summarize(report: &Value, frame: usize) -> (String, Evidence) {
    let raw = format!("{report}\n");
    let digest = sha256_digest(raw.as_bytes());
    let mut summary = json!({"schema":SCHEMA,"frame":frame,"digest":digest,"status":report["status"],
        "revision":report["revision"],"active":report["active"]});
    for field in ["reason", "changed", "diagnostics", "total"] {
        if let Some(value) = report.get(field) {
            summary[field] = value.clone();
        }
    }
    for field in ["seed_work", "work"] {
        if let Some(value) = report.get(field) {
            summary[field] = counts(value);
        }
    }
    if let Some(matched) = report["cold"].get("matched") {
        summary["cold"] = matched.clone();
    }
    (format!("{summary}\n"), Evidence { frame, digest, raw })
}

impl Evidence {
    pub(super) fn len(&self) -> usize {
        self.raw.len()
    }
}

// A readback is not a new edit. Even a bad digest leaves the previous
// evidence available for a correctly bound retry.
pub(super) fn readback(line: &[u8], last: Option<&Evidence>) -> Option<(String, bool)> {
    let request = serde_json::from_slice::<Value>(line).ok()?;
    if request.get("schema")?.as_str()? != FETCH {
        return None;
    }
    if let (Ok(req), Some(saved)) = (serde_json::from_slice::<Readback>(line), last) {
        if req.schema == FETCH && req.frame == saved.frame && req.digest == saved.digest {
            return Some((saved.raw.clone(), true));
        }
    }
    let report = json!({"schema":SCHEMA,"status":"refused","reason":"evidence_mismatch"});
    Some((format!("{report}\n"), false))
}
