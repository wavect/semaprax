//! Transport inventory from checked bindings. Neither generated JavaScript
//! nor the human API listing is a source of type or permission information.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::model::{Entity, Field, Model};
use super::Ty;

fn fields(items: &[Field]) -> Vec<Value> {
    items
        .iter()
        .map(|field| match (&field.reference, &field.ty) {
            (Some(path), _) => json!({"name": field.name, "type": "ref", "ref": path}),
            (None, Ty::Enum(name)) => {
                json!({"name": field.name, "type": "enum", "enum": name})
            }
            (None, Ty::Upload(max)) => {
                json!({"name": field.name, "type": "upload", "max_bytes": max})
            }
            (None, ty) => json!({"name": field.name, "type": ty.js_name()}),
        })
        .collect()
}

/// One inventory feeds the agent graph, schema digest and API description.
pub(super) fn handlers(e: &Entity) -> Vec<Value> {
    e.routes
        .iter()
        .map(|route| {
            let (inputs, response) = match &route.action {
                Some(name) => {
                    let (_, inputs) = e
                        .action_inputs
                        .iter()
                        .find(|(verb, _)| verb == name)
                        .expect("checked route has an action binding");
                    (fields(inputs), json!({"kind":"row"}))
                }
                None => {
                    let fields: Vec<_> = route
                        .view_fields
                        .iter()
                        .map(|name| {
                            let ty = super::model::Presentation::View
                                .field_type(name)
                                .expect("checked view has an admitted field");
                            json!({"name":name, "type":ty.js_name()})
                        })
                        .collect();
                    (Vec::new(), json!({"kind":"view","fields":fields}))
                }
            };
            json!({"id":route.id,"handler":route.handler,"method":route.method,
            "path":route.path,"access":route.access,"action":route.action,
            "inputs":inputs,"response":response,"status":200})
        })
        .collect()
}

fn entity(e: &Entity) -> Value {
    let actions: Vec<_> = e
        .action_inputs
        .iter()
        .filter(|_| e.routes.is_empty())
        .map(|(name, inputs)| {
            json!({
                "name": name,
                "method": "POST",
                "path": format!("/api/{}/{{id}}/actions/{name}", e.path),
                "guarded_path": format!("/api/{}/{{id}}/actions/{name}/guarded", e.path),
                "status": 200,
                "inputs": fields(inputs),
            })
        })
        .collect();
    let mut value = json!({
        "name": e.name, "path": e.path,
        "fields": fields(&e.fields),
        "computed": fields(&e.computed_fields),
        "actions": actions,
        "read_policy": e.can_read.is_some(),
        "write_policy": e.can_write.is_some(),
    });
    if e.can_delete.is_some() {
        value["delete_policy"] = Value::Bool(true);
    }
    if e.projected() {
        value["projected"] = Value::Bool(true);
    }
    if !e.routes.is_empty() {
        value["handlers"] = Value::Array(handlers(e));
    }
    value
}

fn routes(accounts: bool) -> Value {
    // All entities share these routes. The only extra per-entity endpoints
    // are the explicitly declared actions in the entity's inventory.
    let mut routes = json!({
        "list": {"method":"GET","path":"/api/{entity}","status":200,
                 "query":{"q":"string","{enum_field}":"case","filter.{enum_field}":"case","filter.{bool_field}":"true_or_false","filter.{ref_field}":"positive_i64","format":"csv"},
                 "reserved":["q","format"],"invalid_query":400},
        "labels":{"method":"GET","path":"/api/~labels","status":200,
                  "query":{"entity":"one_or_more_distinct_paths"},"invalid_query":400},
        "dashboard":{"method":"GET","path":"/api/~dashboard","status":200},
        "readiness":{"method":"GET","path":"/api/~ready","status":204,
                     "head":true,"unavailable":503,"authentication":"none"},
        "page": {"method":"GET","path":"/api/{entity}/page","status":200,
                 "query":{"limit":{"required":true,"min":1,"max":100},
                          "after":"exclusive_positive_i64","q":"string","filter.{enum_field}":"case","filter.{bool_field}":"true_or_false","filter.{ref_field}":"positive_i64"},
                 "invalid_query":400},
        "window": {"method":"GET","path":"/api/{entity}/window","status":200,
                   "query":{"page":{"required":true,"min":1,"max":2147483647},
                          "q":"string","filter.{enum_field}":"case","filter.{bool_field}":"true_or_false","filter.{ref_field}":"positive_i64",
                          "sort":"id_or_stored_or_computed","dir":"asc_or_desc_requires_sort","labels":"page"},
                   "invalid_query":400},
        "detail": {"method":"GET","path":"/api/{entity}/{id}","status":200},
        "create": {"method":"POST","path":"/api/{entity}","status":201,"body":"fields"},
        "create_once": {"method":"POST","path":"/api/{entity}/once","status":201,"body":"fields"},
        "create_status": {"method":"GET","path":"/api/{entity}/once","status":200,
            "response":{"committed":"bool"},"access":"create","snapshot":true},
        "update": {"method":"PUT","path":"/api/{entity}/{id}","status":200,"body":"fields"},
        "delete": {"method":"DELETE","path":"/api/{entity}/{id}","status":204},
        "links": {"method":"GET","path":"/api/{entity}/{id}/links","status":200,
            "query":{"limit":{"required":false,"min":0,"max":25,"format":"literal_canonical_decimal"}},
            "invalid_query":400,"unreadable_parent":404},
        "history": {"method":"GET","path":"/api/{entity}/{id}/history","status":200},
        "audit": {"method":"GET","path":"/api/audit","status":200},
        "csrf": {"method":"GET","path":"/api/session/csrf","status":200},
    });
    if accounts {
        routes["session"] = json!({"method":"GET","path":"/api/session","status":200,
            "signed_in_headers":{"X-Semaprax-Session-Remaining-Ms":{
                "format":"decimal_integer","min":1,"max":28800000}}});
        routes["login"] = json!({"method":"POST","path":"/api/session","status":200,
                                 "body":["login","password"]});
        routes["logout"] = json!({"method":"DELETE","path":"/api/session","status":204});
        routes["sessions"] = json!({"method":"GET","path":"/api/session/all","status":200,
            "optional_headers":{"X-Semaprax-Password-Change":"1"},
            "authentication":"signed_in","response":{"active":"positive_integer",
                "issuedAt":"unix_ms","expiresAt":"unix_ms"}});
        routes["change_password"] = json!({"method":"POST","path":"/api/session/password","status":204,
            "authentication":"signed_in","scope":"current_account","enabled_by":"--self-service-password",
            "body":["current_password","new_password"],"revokes":"all_account_sessions",
            "committed_mirror_failure":503});
        routes["logout_others"] = json!({"method":"DELETE","path":"/api/session/others","status":204,
            "authentication":"signed_in","scope":"current_account","retains_current_session":true,
            "committed_mirror_failure":503});
        routes["logout_all"] = json!({"method":"DELETE","path":"/api/session/all","status":204,
            "authentication":"signed_in","scope":"current_account","committed_mirror_failure":503});
    }
    routes
}

// A helper may mention a private variant which never occurs on the wire.
pub(super) fn exposed_enums(model: &Model, include_actions: bool) -> BTreeMap<&str, &[String]> {
    let mut exposed = BTreeSet::new();
    for entity in &model.entities {
        let inputs = entity
            .action_inputs
            .iter()
            .filter(|_| include_actions)
            .flat_map(|(_, fields)| fields);
        for field in entity
            .fields
            .iter()
            .chain(&entity.computed_fields)
            .chain(inputs)
        {
            if let Ty::Enum(name) = &field.ty {
                exposed.insert(name.as_str());
            }
        }
    }
    model
        .enums
        .iter()
        .filter(|(name, _)| exposed.contains(name.as_str()))
        .map(|(name, cases)| (name.as_str(), cases.as_slice()))
        .collect()
}

/// Request conditions of the generated server. A `serving_policy` names a
/// startup switch and its effect, never whether a process enabled it. A null
/// `get_header` means that no response advertises the policy.
fn preconditions(accounts: bool) -> Value {
    let mut conditions = json!({
        "source":{"header":"X-Semaprax-Source","required":false,"from":"source_digest",
                  "applies_to":"all_api_requests","mismatch":412,
                  "mismatch_header":"X-Semaprax-Source-Mismatch"},
        "csrf":{"header":"X-CSRF-Token","cookie":"csrfSeed","tls_cookie":"__Host-csrfSeed",
                "from":"csrf","required_on":["POST","PUT","DELETE"],"mismatch":403},
        "create_ticket":{"issue":{"method":"GET","path":"/api/session/csrf",
            "header":"X-Semaprax-Create-For","value":"{entity}",
            "response_header":"X-Semaprax-Create-Ticket"},
            "header":"X-Semaprax-Create-Ticket","format":"112_lowercase_hex",
            "required_on":["create_once","create_status"],"missing":428,"rejected":409,
            "serving_policy":{"flag":"--require-create-ticket","default":false,
                "additional_required_on":["create"],
                "get_header":"X-Semaprax-Require-Create-Ticket","value":"1"},
            "binding":["csrfSeed","session"]},
        "session":null,
    });
    // The digest also covers the title and bundled runtime, which this
    // source inventory does not fix. Name its origin instead of a value.
    conditions["projection"] = json!({
        "header":"X-Semaprax-Projection","required":false,
        "from":"deployed_schema.projectionDigest",
        "covers":["source_digest","schema_body_with_title","runtime_files"],
        "applies_to":"all_api_requests","mismatch":412,
        "mismatch_header":"X-Semaprax-Source-Mismatch",
        "serving_policy":{"flag":"--require-projection","default":false,
            "applies_to":"all_api_requests","except":["readiness"],
            "missing":412,"get_header":null},
    });
    // Without a digest, a guarded action fails its row comparison (412).
    // The switch refuses unguarded writes earlier (428), including every
    // ordinary action URL even when the request supplies the row header.
    conditions["row_match"] = json!({
        "header":"X-Semaprax-If-Row","required":false,
        "detail_header":"X-Semaprax-Row",
        "applies_to":["update","delete","guarded_action"],
        "required_on":["guarded_action"],"missing":412,"mismatch":412,
        "serving_policy":{"flag":"--require-row-guards","default":false,
            "additional_required_on":["update","delete"],"missing":428,
            "unguarded_action":{"status":428,"even_with_header":true,"use":"guarded_path"},
            "get_header":"X-Semaprax-Require-Row","value":"1"},
    });
    if accounts {
        let except = ["csrf", "login", "session", "readiness"];
        conditions["session"] = json!({
            "header":"X-Semaprax-Session","required":false,"from":"session",
            "response_header":"X-Semaprax-Session",
            "cookie":"sid","tls_cookie":"__Host-sid",
            "except":except,"missing":401,"mismatch":401,
            "required_on":["sessions","logout_all","logout_others","change_password"],
            "serving_policy":{"flag":"--require-session-pin","default":false,
                "applies_to":"all_api_requests","except":except,
                "missing":401,"get_header":null},
        });
    }
    conditions
}

/// What only a running process can establish. TLS selects every `tls_cookie`.
fn serving() -> Value {
    json!({
        "active_settings":"not_recorded","default":"flag_absent",
        "tls":{"flags":["--https-origin","--tls-cert","--tls-key"],"default":false,
               "cookie_names":"tls_cookie"},
    })
}

pub(super) fn render(model: &Model, module: &str, digest: &str, scoped: bool) -> String {
    let entities: Vec<_> = model.entities.iter().map(entity).collect();
    let enums = exposed_enums(model, true);
    let account = model
        .login
        .as_ref()
        .map(|(entity, login)| json!({"entity":entity,"login":login,"password":{"write_only":true,"min_bytes":8,"required_on_create_outside_setup":true}}));
    let mut contract = json!({
        "schema":"semaprax.webapp-api.v1", "source_digest":digest, "module":module,
        "account":account, "enums":enums, "entities":entities,
        "routes":routes(model.login.is_some()),
        "preconditions":preconditions(model.login.is_some()),
        "serving":serving(),
        "authority":{
            "authentication":if model.login.is_some() { "session_cookie_or_setup" } else { "none" },
            "authorization":"server","unreadable_row":404,"denied":403
        },
        "wire":{
            "id":"positive_i64","int":"i64","ref":"positive_i64","float":"finite_f64",
            "links":{"groups":"schema_entity_then_field","fields":["entity","field","labels"],
                "labels":"readable_matching_labels_in_collection_order",
                "limited":{"when":"limit=N","fields":["entity","field","total","labels"],
                    "total":"readable_matches","labels":"first_min_limit_total_in_collection_order"}},
            "labels":{"groups":"request_order","labels":"readable_collection_order",
                      "fields":{"id":"positive_i64","label":"first_string_or_hash_id"}},
            "dashboard":{"keys":"all_entity_paths","integers":"decimal_i64_strings",
                         "default":["count","enums"],"summary":"inputs","error":"overflow"},
            "page":{"rows":"array","order":"id_ascending","next_after":"last_id_if_more_else_null"},
            "window":{"page":"clamped_one_based","total":"readable_matches","rows":"array",
                "size":25,"order":"collection_or_stable_sort",
                "labels":{"when":"labels=page","groups":"displayed_references_in_schema_order",
                    "ids":"readable_distinct_in_page_then_field_order"}},
            "computed_error":{"error":"string"},"action_body":"exact_input_keys",
            "max_body_bytes":1048576
        }
    });
    if model
        .entities
        .iter()
        .flat_map(|e| &e.routes)
        .any(|r| r.verified())
    {
        contract["authority"]["authentication"] = json!("session_cookie_or_verified_bearer");
    }
    if model.has_uploads() {
        contract["uploads"] = json!({
            "enabled_by":"--allow-uploads","disabled":403,
            "content_type":"multipart/form-data","row_part":"~row","file_parts":"upload_field_names",
            "create":{"requires":"X-Semaprax-Create-Ticket","missing":428},
            "update":{"requires":"X-Semaprax-If-Row","missing":428,"omitted_file":"retained"},
            "download":{"method":"GET","path":"/api/{entity}/{id}/uploads/{field}","status":200,
                "content_type":"application/octet-stream"},
            "descriptor":{"name":"client_data","size":"bytes","sha256":"lowercase_hex"},
            "max_part_header_bytes":4096,"max_name_bytes":255,"max_stored_bytes":16777216,
            "concurrent":4,"malformed":400,"too_large":413,"storage_full":507,"busy":503
        });
    }
    if model.has_live() {
        let entities: serde_json::Map<String, Value> = model
            .entities
            .iter()
            .filter_map(|e| e.live.map(|events| (e.path.clone(), json!(events))))
            .collect();
        contract["live"] = json!({
            "enabled_by":"--live-updates","disabled":403,
            "method":"GET","path":"/api/~live","status":200,"content_type":"text/event-stream",
            "entities":entities,
            "requires":["X-Semaprax-Session"],
            "cursor":{"from":"X-Semaprax-Live","resume":"Last-Event-ID","format":"opaque"},
            "events":{"ready":"{}","change":["entity","id","row_or_null"],"reset":"read_again"},
            "delivery":"current_state_at_least_once",
            "max_frame_bytes":262144,"max_streams":64,"max_account_streams":8,
            "stall_ms":10000,"keep_alive_ms":15000,"busy":503
        });
    }
    if scoped {
        contract["selection"] = model.entities.iter().map(|e| json!(e.path)).collect();
    }
    format!("{contract}\n")
}
