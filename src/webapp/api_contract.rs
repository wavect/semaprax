//! Transport inventory from checked bindings. Neither generated JavaScript
//! nor the human API listing is a source of type or permission information.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::model::{Entity, Field, Model};
use super::Ty;

fn fields<'a>(items: &'a [Field], exposed: &mut BTreeSet<&'a str>) -> Vec<Value> {
    items
        .iter()
        .map(|field| match (&field.reference, &field.ty) {
            (Some(path), _) => json!({"name": field.name, "type": "ref", "ref": path}),
            (None, Ty::Enum(name)) => {
                exposed.insert(name);
                json!({"name": field.name, "type": "enum", "enum": name})
            }
            (None, ty) => json!({"name": field.name, "type": ty.js_name()}),
        })
        .collect()
}

fn entity<'a>(e: &'a Entity, exposed: &mut BTreeSet<&'a str>) -> Value {
    let actions: Vec<_> = e
        .action_inputs
        .iter()
        .map(|(name, inputs)| {
            json!({
                "name": name,
                "method": "POST",
                "path": format!("/api/{}/{{id}}/actions/{name}", e.path),
                "status": 200,
                "inputs": fields(inputs, exposed),
            })
        })
        .collect();
    json!({
        "name": e.name, "path": e.path,
        "fields": fields(&e.fields, exposed),
        "computed": fields(&e.computed_fields, exposed),
        "actions": actions,
        "read_policy": e.can_read.is_some(),
        "write_policy": e.can_write.is_some(),
    })
}

fn routes(accounts: bool) -> Value {
    // All entities share these routes. The only extra per-entity endpoints
    // are the explicitly declared actions in the entity's inventory.
    let mut routes = json!({
        "list": {"method":"GET","path":"/api/{entity}","status":200,
                 "query":{"q":"string","{enum_field}":"case","format":"csv"}},
        "detail": {"method":"GET","path":"/api/{entity}/{id}","status":200},
        "create": {"method":"POST","path":"/api/{entity}","status":201,"body":"fields"},
        "update": {"method":"PUT","path":"/api/{entity}/{id}","status":200,"body":"fields"},
        "delete": {"method":"DELETE","path":"/api/{entity}/{id}","status":204},
        "history": {"method":"GET","path":"/api/{entity}/{id}/history","status":200},
        "audit": {"method":"GET","path":"/api/audit","status":200},
        "csrf": {"method":"GET","path":"/api/session/csrf","status":200},
    });
    if accounts {
        routes["session"] = json!({"method":"GET","path":"/api/session","status":200});
        routes["login"] = json!({"method":"POST","path":"/api/session","status":200,
                                 "body":["login","password"]});
        routes["logout"] = json!({"method":"DELETE","path":"/api/session","status":204});
    }
    routes
}

pub(super) fn render(model: &Model, module: &str, digest: &str) -> String {
    let mut exposed = BTreeSet::new();
    let entities: Vec<_> = model
        .entities
        .iter()
        .map(|e| entity(e, &mut exposed))
        .collect();
    // Model enums are monomorphic, payload-free variants. A helper may use
    // a private variant which never occurs in an HTTP input or output.
    let enums: BTreeMap<_, _> = model
        .enums
        .iter()
        .filter(|(name, _)| exposed.contains(name.as_str()))
        .collect();
    let account = model
        .login
        .as_ref()
        .map(|(entity, login)| json!({"entity":entity,"login":login}));
    let session = model.login.as_ref().map(|_| {
        json!({
            "header":"X-Semaprax-Session","required":false,"from":"session",
            "except":["csrf","login","session"],"mismatch":401,
        })
    });
    let contract = json!({
        "schema":"semaprax.webapp-api.v1", "source_digest":digest, "module":module,
        "account":account, "enums":enums, "entities":entities,
        "routes":routes(model.login.is_some()),
        "preconditions":{
            "csrf":{"header":"X-CSRF-Token","cookie":"csrfSeed","from":"csrf",
                    "required_on":["POST","PUT","DELETE"],"mismatch":403},
            "session":session,
            "row_match":{"header":"X-Semaprax-If-Row","required":false,
                         "applies_to":["update","delete"],"mismatch":412}
        },
        "authority":{
            "authentication":if model.login.is_some() { "session_cookie_or_setup" } else { "none" },
            "authorization":"server","unreadable_row":404,"denied":403
        },
        "wire":{
            "id":"positive_i64","int":"i64","ref":"positive_i64","float":"finite_f64",
            "computed_error":{"error":"string"},"action_body":"exact_input_keys",
            "max_body_bytes":1048576
        }
    });
    format!("{contract}\n")
}
