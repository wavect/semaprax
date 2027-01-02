//! Webapp generation and client projections through the actual binary.
use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[path = "webapp_rust_sessions.rs"]
mod rust_sessions;
#[path = "webapp_verify_site.rs"]
mod verify_site;

fn webapp(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("webapp")
        .args(args)
        .current_dir(root)
        .output()
        .unwrap()
}

fn stable(root: &Path, first: &[&str], second: &[&str]) -> String {
    let a = webapp(root, first);
    same_result(&a, &webapp(root, second));
    assert!(a.status.success() && a.stderr.is_empty(), "{a:?}");
    let text = String::from_utf8(a.stdout).unwrap();
    assert!(text.ends_with('\n'));
    text
}

fn entity_modules(rust: &str) -> Vec<&str> {
    rust.lines()
        .filter_map(|line| line.strip_prefix("pub mod ")?.strip_suffix(" {"))
        .filter(|name| !matches!(*name, "client" | "enums" | "actions"))
        .collect()
}

fn unchanged(root: &Path, source: &[u8]) {
    assert_eq!(fs::read(root.join("app.spx")).unwrap(), source);
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

fn source_digest(source: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut digest = String::from("sha256:");
    for byte in Sha256::digest(source) {
        write!(digest, "{byte:02x}").unwrap();
    }
    digest
}

fn inventory(example: &str, module: &str) -> Value {
    let root = fixture();
    let source = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(example)).unwrap();
    fs::write(root.join("app.spx"), &source).unwrap();
    let digest = source_digest(&source);
    let text = stable(
        &root,
        &["app.spx", "--api", "--json"],
        &["--json", "--api", "app.spx"],
    );
    let doc: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(text, format!("{doc}\n"));
    assert_eq!(doc["schema"], "semaprax.webapp-api.v1");
    assert_eq!(doc["source_digest"], digest);
    assert_eq!(doc["module"], module);
    assert_eq!(
        doc["account"],
        json!({"entity":"member","login":"email","password":{"write_only":true,"min_bytes":8,"required_on_create_outside_setup":true}})
    );
    let routes = &doc["routes"];
    let human = webapp(&root, &["app.spx", "--api"]);
    assert!(human.status.success());
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.contains("DELETE /api/session/others"));
    assert!(human.contains("X-Semaprax-Session-Remaining-Ms from 1 to 28800000"));
    assert_eq!(
        routes["session"]["signed_in_headers"],
        json!({"X-Semaprax-Session-Remaining-Ms":{
            "format":"decimal_integer","min":1,"max":28800000}})
    );
    assert!(human.contains("X-Semaprax-Create-Ticket on POST /api/<entity>/once"));
    let ticket = &doc["preconditions"]["create_ticket"];
    assert_eq!(ticket["issue"]["header"], "X-Semaprax-Create-For");
    assert!(human.contains("GET /api/<entity>/once with the same ticket"));
    assert_eq!(
        ticket["required_on"],
        json!(["create_once", "create_status"])
    );
    assert_eq!(
        routes["create_status"]["response"],
        json!({"committed":"bool"})
    );
    assert_eq!(routes["create_status"]["access"], "create");
    assert_eq!(routes["create_status"]["snapshot"], true);
    assert_eq!(ticket["header"], "X-Semaprax-Create-Ticket");
    assert!(human.contains("--require-create-ticket"));
    assert_eq!(
        ticket["serving_policy"],
        json!({"flag":"--require-create-ticket","default":false,
               "additional_required_on":["create"],
               "get_header":"X-Semaprax-Require-Create-Ticket","value":"1"})
    );
    assert_eq!(ticket["missing"], 428);
    assert_eq!(ticket["rejected"], 409);
    assert!(human.contains("GET|DELETE /api/session/all (signed in, X-Semaprax-Session required)"));
    assert!(human.contains("POST /api/session/password (--self-service-password"));
    for (name, method, path, status) in [
        ("list", "GET", "/api/{entity}", 200),
        ("dashboard", "GET", "/api/~dashboard", 200),
        ("labels", "GET", "/api/~labels", 200),
        ("page", "GET", "/api/{entity}/page", 200),
        ("window", "GET", "/api/{entity}/window", 200),
        ("detail", "GET", "/api/{entity}/{id}", 200),
        ("create", "POST", "/api/{entity}", 201),
        ("create_once", "POST", "/api/{entity}/once", 201),
        ("create_status", "GET", "/api/{entity}/once", 200),
        ("update", "PUT", "/api/{entity}/{id}", 200),
        ("delete", "DELETE", "/api/{entity}/{id}", 204),
        ("links", "GET", "/api/{entity}/{id}/links", 200),
        ("history", "GET", "/api/{entity}/{id}/history", 200),
        ("audit", "GET", "/api/audit", 200),
        ("csrf", "GET", "/api/session/csrf", 200),
        ("session", "GET", "/api/session", 200),
        ("login", "POST", "/api/session", 200),
        ("logout", "DELETE", "/api/session", 204),
        ("sessions", "GET", "/api/session/all", 200),
        ("logout_others", "DELETE", "/api/session/others", 204),
        ("logout_all", "DELETE", "/api/session/all", 204),
        ("change_password", "POST", "/api/session/password", 204),
    ] {
        assert_eq!(routes[name]["method"], method);
        assert_eq!(routes[name]["path"], path);
        assert_eq!(routes[name]["status"], status);
    }
    assert_eq!(
        routes["page"]["query"],
        json!({"limit":{"required":true,"min":1,"max":100},"after":"exclusive_positive_i64",
            "q":"string","filter.{enum_field}":"case","filter.{bool_field}":"true_or_false","filter.{ref_field}":"positive_i64"})
    );
    assert_eq!(routes["list"]["query"]["filter.{enum_field}"], "case");
    assert_eq!(
        routes["list"]["query"]["filter.{bool_field}"],
        "true_or_false"
    );
    assert_eq!(
        routes["list"]["query"]["filter.{ref_field}"],
        "positive_i64"
    );
    assert_eq!(routes["list"]["reserved"], json!(["q", "format"]));
    assert_eq!(routes["list"]["invalid_query"], 400);
    assert_eq!(
        doc["wire"]["dashboard"],
        json!({
            "keys":"all_entity_paths","integers":"decimal_i64_strings",
            "default":["count","enums"],"summary":"inputs","error":"overflow"
        })
    );
    assert_eq!(
        routes["labels"]["query"]["entity"],
        "one_or_more_distinct_paths"
    );
    assert_eq!(routes["labels"]["invalid_query"], 400);
    assert_eq!(
        routes["links"]["query"],
        json!({"limit":{"required":false,"min":0,"max":25,"format":"literal_canonical_decimal"}})
    );
    assert_eq!(routes["links"]["invalid_query"], 400);
    assert_eq!(routes["links"]["unreadable_parent"], 404);
    assert_eq!(
        doc["wire"]["links"],
        json!({"groups":"schema_entity_then_field","fields":["entity","field","labels"],
               "labels":"readable_matching_labels_in_collection_order",
               "limited":{"when":"limit=N","fields":["entity","field","total","labels"],
                   "total":"readable_matches","labels":"first_min_limit_total_in_collection_order"}})
    );
    assert_eq!(
        doc["wire"]["labels"],
        json!({"groups":"request_order","labels":"readable_collection_order",
               "fields":{"id":"positive_i64","label":"first_string_or_hash_id"}})
    );
    assert_eq!(routes["window"]["invalid_query"], 400);
    assert_eq!(
        routes["window"]["query"],
        json!({"page":{"required":true,"min":1,"max":2147483647},
            "q":"string","filter.{enum_field}":"case","filter.{bool_field}":"true_or_false","filter.{ref_field}":"positive_i64",
            "sort":"id_or_stored_or_computed","dir":"asc_or_desc_requires_sort","labels":"page"})
    );
    assert_eq!(
        doc["wire"]["window"],
        json!({"page":"clamped_one_based","total":"readable_matches","rows":"array",
            "size":25,"order":"collection_or_stable_sort",
            "labels":{"when":"labels=page","groups":"displayed_references_in_schema_order",
                "ids":"readable_distinct_in_page_then_field_order"}})
    );
    assert_eq!(routes["page"]["invalid_query"], 400);
    assert_eq!(
        doc["wire"]["page"],
        json!({"rows":"array","order":"id_ascending","next_after":"last_id_if_more_else_null"})
    );
    let pre = &doc["preconditions"];
    assert_eq!(
        pre["source"],
        json!({"header":"X-Semaprax-Source","required":false,"from":"source_digest",
            "applies_to":"all_api_requests","mismatch":412,
            "mismatch_header":"X-Semaprax-Source-Mismatch"})
    );
    assert_eq!(pre["csrf"]["header"], "X-CSRF-Token");
    assert_eq!(pre["session"]["header"], "X-Semaprax-Session");
    assert_eq!(
        pre["session"]["required_on"],
        json!(["sessions", "logout_all", "logout_others", "change_password"])
    );
    for name in ["sessions", "logout_all", "logout_others", "change_password"] {
        assert_eq!(routes[name]["authentication"], "signed_in");
    }
    assert_eq!(routes["logout_others"]["scope"], "current_account");
    assert_eq!(routes["logout_others"]["retains_current_session"], true);
    assert_eq!(routes["logout_all"]["scope"], "current_account");
    assert_eq!(
        routes["sessions"]["optional_headers"],
        json!({"X-Semaprax-Password-Change":"1"})
    );
    let change = &routes["change_password"];
    assert_eq!(change["enabled_by"], "--self-service-password");
    assert_eq!(change["scope"], "current_account");
    assert_eq!(change["body"], json!(["current_password", "new_password"]));
    assert_eq!(change["revokes"], "all_account_sessions");
    assert_eq!(change["committed_mirror_failure"], 503);
    assert_eq!(
        routes["sessions"]["response"],
        json!({
            "active":"positive_integer", "issuedAt":"unix_ms", "expiresAt":"unix_ms"
        })
    );
    assert_eq!(
        pre["row_match"],
        json!({"header":"X-Semaprax-If-Row","detail_header":"X-Semaprax-Row",
            "required":false,"applies_to":["update","delete","guarded_action"],
            "required_on":["guarded_action"],"missing":412,"mismatch":412,
            "serving_policy":{"flag":"--require-row-guards","default":false,
                "additional_required_on":["update","delete"],"missing":428,
                "unguarded_action":{"status":428,"even_with_header":true,"use":"guarded_path"},
                "get_header":"X-Semaprax-Require-Row","value":"1"}})
    );
    unchanged(&root, &source);
    let rust = stable(
        &root,
        &["app.spx", "--rust-client"],
        &["--rust-client", "app.spx"],
    );
    assert!(rust.contains(&format!("pub const SOURCE_DIGEST: &str = \"{digest}\";")));
    if module == "workboard" {
        for absent in [
            "LabeledWindow",
            "__spx_labeled",
            "labeled_window",
            "labels=page",
        ] {
            assert!(!rust.contains(absent), "{absent}");
        }
    }
    let member = rust.split_once("pub mod member {").unwrap().1;
    let member = member.split_once("pub mod ").unwrap().0;
    assert!(member.contains("pub fn get("));
    assert!(!member.contains("pub fn snapshot("));
    assert!(!member.contains("pub struct Fields"));
    let actions = entity(&doc, "task")["actions"].as_array().unwrap();
    let helpers = usize::from(!actions.is_empty());
    assert_eq!(rust.matches("pub fn guarded(").count(), helpers);
    assert_eq!(rust.matches("pub fn request(").count(), helpers);
    assert_eq!(
        rust.matches("client::__spx_action!(").count(),
        actions.len()
    );
    if !actions.is_empty() {
        let guarded = rust.split_once("pub fn guarded(").unwrap().1;
        assert!(guarded.contains("&client::Snapshot<Row>"));
        assert!(guarded.contains("&Input"));
        assert!(guarded.contains("Result<client::Guarded<Row>, client::Error>"));
    }
    for action in actions {
        let name = action["name"].as_str().unwrap();
        let marker = format!("pub mod {name} {{");
        let body = rust.split_once(marker.as_str()).unwrap().1;
        let body = body.split("pub mod ").next().unwrap();
        assert!(body.contains(&format!("client::__spx_action!({name:?});")));
    }
    for private in [
        "TaskView",
        "TaskChanges",
        "TaskSummary",
        "TaskDefaults",
        "TaskForm",
        "f_manager",
        "can_write_own",
        "rt.precondition",
        "Open tasks",
    ] {
        assert!(!text.contains(private), "{private}");
        assert!(!rust.contains(private), "{private}");
    }
    unchanged(&root, &source);
    fs::remove_dir_all(root).unwrap();
    doc
}

fn entity<'a>(doc: &'a Value, path: &str) -> &'a Value {
    doc["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == path)
        .unwrap()
}

#[test]
fn webapp_client_projections_bind_workboard_actions_and_teamdesk_fields() {
    let board = inventory("examples/webapp/workboard.spx", "workboard");
    assert_eq!(board["entities"].as_array().unwrap().len(), 2);
    assert_eq!(board["enums"], json!({"Stage":["Open","Done"]}));
    let task = entity(&board, "task");
    assert_eq!(task["read_policy"], true);
    assert_eq!(task["write_policy"], true);
    assert!(task["fields"]
        .as_array()
        .unwrap()
        .contains(&json!({"name":"review","type":"enum","enum":"Stage"})));
    let actions = task["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 3);
    for (action, name) in actions.iter().zip(["complete", "add_point", "add_points"]) {
        let inputs = if name == "add_points" {
            json!([{"name":"input_amount","type":"int"}])
        } else {
            json!([])
        };
        assert_eq!(
            action,
            &json!({"name":name, "method":"POST", "status":200,
            "path":format!("/api/task/{{id}}/actions/{name}"),
            "guarded_path":format!("/api/task/{{id}}/actions/{name}/guarded"), "inputs": inputs})
        );
    }
    let desk = inventory(
        "benchmarks/webapp-tokens-v2/semaprax/teamdesk.spx",
        "teamdesk",
    );
    assert_eq!(desk["entities"].as_array().unwrap().len(), 20);
    assert_eq!(
        desk["enums"]["TaskStatus"],
        json!(["Todo", "Doing", "Review", "Done"])
    );
    let task = entity(&desk, "task");
    assert_eq!(task["actions"], json!([]));
    assert!(task["fields"]
        .as_array()
        .unwrap()
        .contains(&json!({"name":"project_id","type":"ref","ref":"project"})));
    assert!(task["computed"]
        .as_array()
        .unwrap()
        .contains(&json!({"name":"open","type":"bool"})));
    assert!(entity(&desk, "project")["computed"]
        .as_array()
        .unwrap()
        .contains(&json!({"name":"expenses","type":"float"})));
}

#[test]
fn webapp_client_projections_reject_invalid_bindings_and_option_conflicts_without_writes() {
    let root = fixture();
    let bad = b"module desk; record Job { id: i64, }\nfn one() -> i64 { 1 }\n";
    fs::write(root.join("app.spx"), bad).unwrap();
    for args in [
        &["app.spx", "--api", "--json"][..],
        &["app.spx", "--rust-client"],
    ] {
        let out = webapp(&root, args);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("SPX-WA102"),
            "{out:?}"
        );
        unchanged(&root, bad);
    }
    let good = b"module desk; record Job { points: i64, }\nfn job_double(points: i64) -> i64 { points * 2 }\n";
    fs::write(root.join("app.spx"), good).unwrap();
    for args in [
        &["app.spx", "--json"][..],
        &["app.spx", "--json", "--api", "--json"],
        &["app.spx", "--api", "--api"],
        &["app.spx", "--rust-client", "--rust-client"],
        &["app.spx", "--api", "--rust-client"],
        &["app.spx", "--rust-client", "-o", "out"],
        &["app.spx", "--api", "--json", "--title", "Desk"],
    ] {
        let out = webapp(&root, args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        assert!(out.stdout.is_empty() && !out.stderr.is_empty(), "{args:?}");
        unchanged(&root, good);
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn webapp_source_header_is_one_line_for_unusual_basenames() {
    let root = fixture();
    let source = b"module desk; record Job { points: i64, }\nfn job_double(points: i64) -> i64 { points * 2 }\n";
    let digest = source_digest(source);
    let mut baseline = None;
    for (name, escaped) in [
        ("desk.spx", "desk.spx"),
        ("Job 雪.spx", "Job 雪.spx"),
        ("one\ntwo.spx", r"one\ntwo.spx"),
        (r"one\ntwo.spx", r"one\\ntwo.spx"),
        ("\r\n\t.spx", r"\r\n\t.spx"),
        ("\u{2028}\u{2029}.spx", r"\u{2028}\u{2029}.spx"),
    ] {
        fs::write(root.join(name), source).unwrap();
        let out = webapp(&root, &[name, "-o", "app"]);
        assert!(out.status.success(), "{out:?}");
        let js = fs::read_to_string(root.join("app/schema.js")).unwrap();
        let (_, after_header) = js.split_once('\n').unwrap();
        let (metadata, body) = after_header.split_once('\n').unwrap();
        assert_eq!(metadata, format!("// Source: {escaped} {digest}"));
        assert!(body.ends_with(&format!("export const sourceDigest = {digest:?};\n")));
        assert_eq!(
            baseline.get_or_insert_with(|| body.to_owned()).as_str(),
            body
        );
        assert_eq!(fs::read(root.join(name)).unwrap(), source);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn selected_teamdesk_api_and_rust_keep_verified_wire_dependencies_in_source_order() {
    let root = fixture();
    let source = include_bytes!("../../benchmarks/webapp-tokens-v2/semaprax/teamdesk.spx");
    fs::write(root.join("app.spx"), source).unwrap();
    let run = |args: &[&str]| {
        let out = webapp(&root, args);
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "{args:?} {out:?}"
        );
        unchanged(&root, source);
        String::from_utf8(out.stdout).unwrap()
    };
    let full: Value = serde_json::from_str(&run(&["app.spx", "--api", "--json"])).unwrap();
    assert!(full.get("selection").is_none());
    assert_eq!(full["source_digest"], source_digest(source));
    assert_eq!(full["account"]["entity"], "member");
    assert_eq!(full["entities"].as_array().unwrap().len(), 20);
    let plain = run(&["app.spx", "--api"]);
    assert!(plain.contains("<member.email>"));
    assert!(plain.contains("GET /api/~labels?entity=<entity>"));
    assert!(plain.contains("GET /api/<entity>/page?limit=N; GET /api/<entity>/window?page=N; "));
    assert!(plain.contains("window: append &labels=page"));
    assert!(plain.contains("GET /api/<entity>/<id>/links[?limit=N]"));
    assert!(plain.contains("links: limit=N (canonical decimal 0..25) returns the readable total and first N labels per field"));
    assert!(plain.contains("task project_id->project"));
    let create_ticket_guidance = "For one create per draft, send X-Semaprax-Create-For with the entity path segment on GET /api/session/csrf. Forward X-Semaprax-Create-Ticket on POST /api/<entity>/once. GET /api/<entity>/once with the same ticket and cookies checks whether it has committed so far. With --require-create-ticket the collection POST also requires a ticket (428 if missing). API GETs advertise X-Semaprax-Require-Create-Ticket: 1.";
    assert_eq!(
        plain
            .lines()
            .filter(|line| *line == create_ticket_guidance)
            .count(),
        1
    );

    // Comment sorts before Task alphabetically but follows it in the source.
    for selected in [&["task"][..], &["project", "task", "comment"]] {
        let scoped = |mode: &[&str]| {
            let mut args = vec!["app.spx"];
            args.extend_from_slice(mode);
            for &path in selected {
                args.extend(["--entity", path]);
            }
            let text = run(&args);
            if selected.len() > 1 {
                let mut reversed = Vec::new();
                for &path in selected.iter().rev() {
                    reversed.extend(["--entity", path]);
                }
                reversed.extend_from_slice(mode);
                reversed.push("app.spx");
                assert_eq!(text, run(&reversed));
            }
            text
        };
        let mut expected = full.clone();
        expected["selection"] = json!(selected);
        expected["entities"]
            .as_array_mut()
            .unwrap()
            .retain(|e| selected.contains(&e["path"].as_str().unwrap()));
        expected["enums"]
            .as_object_mut()
            .unwrap()
            .retain(|name, _| {
                matches!(name.as_str(), "TaskStatus" | "Priority")
                    || (name == "ProjectStatus" && selected.contains(&"project"))
            });
        let text = scoped(&["--api", "--json"]);
        assert_eq!(text, format!("{expected}\n"));
        assert!(plain.contains("filter.<bool field>=true|false"));
        assert!(plain.contains("filter.<ref field>=positive_i64"));
        let lines: Vec<_> = plain
            .lines()
            .filter(|line| {
                let first = line.split_whitespace().next().unwrap();
                matches!(first, "auth:" | "routes:" | "links:" | "window:")
                    || *line == create_ticket_guidance
                    || selected.contains(&first)
            })
            .collect();
        assert_eq!(scoped(&["--api"]), format!("{}\n", lines.join("\n")));

        let rust = scoped(&["--rust-client"]);
        assert!(rust.contains(&format!(
            "pub const SOURCE_DIGEST: &str = \"{}\";",
            source_digest(source)
        )));
        assert!(rust.contains("pub mod client {"));
        assert!(rust.contains("pub project_id: i64,"));
        assert_eq!(entity_modules(&rust), selected);
        for name in full["enums"].as_object().unwrap().keys() {
            assert_eq!(
                rust.contains(&format!("pub enum {name} {{")),
                expected["enums"].get(name).is_some(),
                "{name}"
            );
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn selected_paths_are_exact_and_do_not_bypass_other_bindings_or_publish_files() {
    let root = fixture();
    let good = b"module desk; record Job { points: i64, }\nfn job_double(points: i64) -> i64 { points * 2 }\n";
    let bad = b"module desk; record Job { points: i64, } record Other { id: i64, }\nfn job_double(points: i64) -> i64 { points * 2 }\n";
    let refused = |source: &[u8], args: &[&str], code: i32, diagnostic: &str| {
        let out = webapp(&root, args);
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        assert!(
            out.stdout.is_empty() && !out.stderr.is_empty(),
            "{args:?} {out:?}"
        );
        if code == 1 {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains(diagnostic),
                "{args:?} {out:?}"
            );
        }
        unchanged(&root, source);
    };
    fs::write(root.join("app.spx"), bad).unwrap();
    for mode in ["--api", "--rust-client", "--rust-api"] {
        refused(bad, &["app.spx", mode, "--entity", "job"], 1, "SPX-WA102");
    }
    fs::write(root.join("app.spx"), good).unwrap();
    refused(
        good,
        &["app.spx", "--api", "--json", "--entity", "Job"],
        1,
        "SPX-WA107",
    );
    for mode in ["--api", "--rust-client", "--rust-api"] {
        for path in ["job", "Job", "/api/job", "missing"] {
            refused(
                good,
                &["app.spx", mode, "--entity", "job", "--entity", path],
                1,
                "SPX-WA107",
            );
        }
        for options in [
            &[][..],
            &["--json"],
            &["job", "-o", "out"],
            &["job", "--title", "Desk"],
        ] {
            let mut args = vec!["app.spx", mode, "--entity"];
            args.extend_from_slice(options);
            refused(good, &args, 2, "");
        }
    }
    for args in [
        &["app.spx", "--entity", "job"][..],
        &["app.spx", "--read-only"],
        &["app.spx", "--read-only", "--output", "out"],
        &["app.spx", "--api", "--json", "--read-only"],
        &["app.spx", "--rust-api", "--read-only", "--read-only"],
        &["app.spx", "--read-only", "--rust-client", "--read-only"],
        &["app.spx", "--rust-client", "--read-only", "-o", "out"],
        &["app.spx", "--rust-api", "--read-only", "--title", "Desk"],
        &["app.spx", "--rust-client", "--entity", "--read-only"],
        &["app.spx", "--rust-api", "--rust-api"],
        &["app.spx", "--api", "--rust-api"],
        &["app.spx", "--rust-api", "--rust-client"],
        &["app.spx", "--json", "--rust-api"],
        &["app.spx", "--rust-api", "-o", "out"],
        &["app.spx", "--rust-api", "--title", "Desk"],
        &["app.spx", "--title", "--rust-api"],
        &["app.spx", "--output", "--rust-api"],
        &["app.spx", "--entity", "job", "--api", "--rust-client"],
        &["app.spx", "--entity", "job", "--json", "--rust-client"],
    ] {
        refused(good, args, 2, "");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rust_api_inventory_binds_source_permissions_actions_and_selected_order() {
    let root = fixture();
    let board = include_bytes!("../../examples/webapp/workboard.spx");
    fs::write(root.join("app.spx"), board).unwrap();
    let text = stable(
        &root,
        &["app.spx", "--rust-api"],
        &["--rust-api", "app.spx"],
    );
    unchanged(&root, board);
    assert!(text.starts_with(&format!("Rust API workboard {}\n", source_digest(board))));
    assert!(!text.contains("labeled_window") && !text.contains("LabeledWindow"));
    let (legend, entities) = text.split_once("mod member [read-only]\n").unwrap();
    for op in ["list", "get", "window", "replace"] {
        assert!(legend.contains(op), "{legend}");
    }
    assert!(text
        .lines()
        .any(|line| line == "enum enums::Stage {Open, Done}"));
    assert!(legend.contains("actions::<verb>::request(id, &Input)? -> Row"));
    assert!(legend.contains(concat!(
        "actions::<verb>::guarded(&client::Snapshot<Row>, &Input)?",
        " -> client::Guarded<Row>"
    )));
    let (member, task) = entities.split_once("mod task [read-write]\n").unwrap();
    assert!(!member.contains("Fields {") && !member.contains("actions::"));
    assert!(!member.contains("password:"));
    assert!(member
        .contains("Filters {search:Option<String>, active:Option<bool>, viewer:Option<bool>}"));
    assert!(
        task.contains("Fields {title:String, points:i64, stage:enums::Stage, review:enums::Stage}")
    );
    assert!(task.contains("actions::add_points::Input {input_amount:i64}"));
    assert!(task.contains("actions::complete::Input {}"));
    assert!(!text.contains("mod task_changes"));
    let account = stable(
        &root,
        &["app.spx", "--rust-api", "--entity", "member"],
        &["--entity", "member", "--rust-api", "app.spx"],
    );
    assert!(account
        .contains("mod member [read-only]\n  Stored {email:String, active:bool, viewer:bool}"));
    for absent in [
        "mod task ",
        "enum enums::Stage",
        "create(",
        "delete(",
        "snapshot",
        "actions::",
    ] {
        assert!(!account.contains(absent), "{absent}");
    }
    unchanged(&root, board);

    let desk = include_bytes!("../../benchmarks/webapp-tokens-v2/semaprax/teamdesk.spx");
    fs::write(root.join("app.spx"), desk).unwrap();
    let selected = stable(
        &root,
        &[
            "app.spx",
            "--rust-api",
            "--entity",
            "payment",
            "--entity",
            "task",
        ],
        &[
            "--entity",
            "task",
            "--rust-api",
            "--entity",
            "payment",
            "app.spx",
        ],
    );
    unchanged(&root, desk);
    assert!(selected.starts_with(&format!("Rust API teamdesk {}\n", source_digest(desk))));
    assert_eq!(
        selected
            .lines()
            .filter(|line| line.starts_with("mod "))
            .collect::<Vec<_>>(),
        ["mod task [read-write]", "mod payment [read-write]"]
    );
    assert!(selected
        .contains("Fields {project_id:i64, milestone_id:i64, sprint_id:i64, member_id:i64,"));
    assert!(selected.contains("Computed {remaining:i64, overrun:bool, weight:i64, open:bool}"));
    assert!(selected.contains("enum enums::Priority {"));
    assert!(!selected.contains("enum enums::Role {"));
    assert!(!selected.contains("actions::"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn read_only_rust_projections_keep_typed_reads_and_omit_write_support() {
    let root = fixture();
    let board = include_bytes!("../../examples/webapp/workboard.spx");
    let repairs = include_bytes!("../../examples/webapp/repairs.spx");
    for (source, selection, modules) in [
        (&board[..], &[][..], &["member", "task"][..]),
        (&repairs[..], &["--entity", "repair"][..], &["repair"][..]),
    ] {
        fs::write(root.join("app.spx"), source).unwrap();
        let reader = |mode| {
            let mut first = vec!["app.spx", mode, "--read-only"];
            first.extend_from_slice(selection);
            let mut second = selection.to_vec();
            second.extend(["--read-only", mode, "app.spx"]);
            stable(&root, &first, &second)
        };
        let api = reader("--rust-api");
        let rust = reader("--rust-client");
        let digest = source_digest(source);
        assert!(api.contains(&digest) && rust.contains(&digest));
        assert_eq!(entity_modules(&rust), modules);
        assert_eq!(
            api.lines().filter(|l| l.starts_with("mod ")).count(),
            modules.len()
        );
        for name in modules {
            assert!(api.contains(&format!("mod {name} [read-only]\n  Stored {{")));
        }
        for op in ["list", "get", "filtered", "labels", "page", "window", "csv"] {
            assert!(api.contains(&format!("{op}(")), "{op}");
            assert!(rust.contains(&format!("pub fn {op}(")), "{op}");
        }
        assert!(rust.contains("pub fn send_with<"));
        assert!(rust.contains("pub async fn send_with_async<"));
        for absent in [
            "Fields {",
            "snapshot",
            "actions::",
            "create(",
            "delete(",
            "replace(",
        ] {
            assert!(!api.contains(absent), "{absent}");
        }
        for absent in [
            "struct Fields",
            "struct Snapshot",
            "struct Guarded",
            "fn snapshot",
            "mod actions",
            "__spx_writes",
            "__spx_action",
            "fn create",
            "fn replace",
            "fn delete",
            "fn action",
            "fn encode(",
            "BodyBuffer",
            "serde_json::to_writer",
        ] {
            assert!(!rust.contains(absent), "{absent}");
        }
        if !selection.is_empty() {
            assert!(api.contains("technician_id:Option<client::ReferenceId>"));
            assert!(rust.contains("pub technician_id: Option<client::ReferenceId>"));
            assert!(api.contains("labeled_window columns: technician_id"));
            assert!(rust.contains("pub fn labeled_window("));
            assert!(rust.contains("client::__spx_labeled!("));
        } else {
            assert!(api.contains("Stored {title:String, points:i64, stage:enums::Stage"));
            let writer = webapp(&root, &["app.spx", "--rust-client"]);
            assert!(writer.status.success());
            let writer = String::from_utf8(writer.stdout).unwrap();
            for present in [
                "pub struct Fields",
                "pub fn snapshot(",
                "pub mod actions",
                "fn encode(",
            ] {
                assert!(writer.contains(present), "{present}");
            }
        }
        unchanged(&root, source);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn selected_rust_links_keep_schema_order_without_child_modules() {
    let root = fixture();
    let source = b"module lessons;
record Topic { title: string, }
record Lesson { title: string, topic_id: i64, }
record Entry { topic_id: i64, }
record Note { points: i64, }
fn note_topic_id(points: i64) -> i64 { points }
";
    fs::write(root.join("app.spx"), source).unwrap();
    for flags in [&[][..], &["--read-only"][..]] {
        for (module, groups) in [
            ("topic", Some("lesson.topic_id, entry.topic_id")),
            ("lesson", None),
        ] {
            let selected = |mode| {
                let mut args = vec!["app.spx", mode, "--entity", module];
                args.extend_from_slice(flags);
                let out = webapp(&root, &args);
                assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
                String::from_utf8(out.stdout).unwrap()
            };
            let api = selected("--rust-api");
            let client = selected("--rust-client");
            assert_eq!(entity_modules(&client), [module]);
            assert_eq!(api.lines().filter(|l| l.starts_with("mod ")).count(), 1);
            let count = usize::from(groups.is_some());
            let (_, body) = client.split_once(&format!("pub mod {module} {{")).unwrap();
            assert_eq!(body.matches("client::__spx_links!(").count(), count);
            for marker in ["pub struct LinkGroup", "pub fn links("] {
                assert_eq!(client.matches(marker).count(), count, "{marker}");
            }
            assert_eq!(
                api.matches("links(id:i64, limit:u8)? -> Vec<client::LinkGroup>")
                    .count(),
                count
            );
            let listed = api
                .lines()
                .filter_map(|line| line.strip_prefix("  links groups: "));
            assert!(listed.eq(groups), "{api}");
            unchanged(&root, source);
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn selected_rust_windows_expose_only_displayed_references_without_target_modules() {
    let root = fixture();
    let browser = "platform-tests/webapp-browser-v1";
    for (path, module, column) in [
        (format!("{browser}/lesson.spx"), "lesson", "topic_id"),
        (format!("{browser}/links.spx"), "node", "node_id"),
        (
            "examples/webapp/repairs.spx".into(),
            "repair",
            "technician_id",
        ),
    ] {
        let source = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap();
        fs::write(root.join("app.spx"), &source).unwrap();
        let selected = |mode| {
            stable(
                &root,
                &["app.spx", mode, "--entity", module],
                &["--entity", module, mode, "app.spx"],
            )
        };
        let api = selected("--rust-api");
        let (legend, entity) = api.split_once(&format!("mod {module} ")).unwrap();
        assert!(legend.contains("client::ReferenceId::new(id:i64)?"));
        assert!(entity.contains(&format!("{column}:Option<client::ReferenceId>")));
        assert!(legend.contains("labeled_window("));
        assert!(legend.contains("client::LabeledWindow<Row>"));
        assert_eq!(api.lines().filter(|l| l.starts_with("mod ")).count(), 1);
        let columns: Vec<_> = entity
            .lines()
            .filter_map(|line| line.strip_prefix("  labeled_window columns: "))
            .collect();
        assert_eq!(columns, [column]);

        let client = selected("--rust-client");
        assert_eq!(entity_modules(&client), [module]);
        let (_, body) = client.split_once(&format!("pub mod {module} {{")).unwrap();
        assert_eq!(client.matches("client::__spx_labeled!(").count(), 1);
        let body = body.split("\npub mod ").next().unwrap();
        assert!(body.contains("client::__spx_labeled!("));
        if module == "node" {
            assert!(body.contains("client::__spx_links!("));
            assert!(entity.contains("  links groups: node.node_id\n"));
        }
        unchanged(&root, &source);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rust_api_names_match_client_escapes_in_fields_actions_and_filters() {
    let root = fixture();
    let edge = include_bytes!("../../platform-tests/webapp-browser-v1/rust-client/edge.spx");
    fs::write(root.join("app.spx"), edge).unwrap();
    let text = stable(
        &root,
        &["app.spx", "--rust-api"],
        &["--rust-api", "app.spx"],
    );
    unchanged(&root, edge);
    assert!(text.starts_with(&format!("Rust API edge {}\n", source_digest(edge))));
    assert!(text.contains("mod spx_636c69656e74 "));
    assert!(text.contains("enum enums::Mode {Open, Closed, spx_64796e, spx_7370785f363437393665}"));
    assert!(text.contains("Fields {spx_64796e:i64, spx_7370785f363437393665:bool, label:String, marker:char, weight:f64, mode:enums::Mode}"));
    assert!(
        text.contains("actions::spx_756e696f6e::Input {input_weight:f64, input_mode:enums::Mode}")
    );
    assert!(text.contains("Filters {search:Option<String>, spx_7370785f363437393665:Option<bool>, mode:Option<enums::Mode>}"));
    let (_, probe) = text.split_once("mod probe [read-write]").unwrap();
    assert!(probe
        .contains("Fields {search:enums::Mode, spx_7370785f373336353631373236333638:enums::Mode,"));
    assert!(probe.contains(concat!(
        "Filters {search:Option<String>, spx_736561726368:Option<enums::Mode>, ",
        "spx_7370785f373336353631373236333638:Option<enums::Mode>, ",
        "q:Option<enums::Mode>, format:Option<enums::Mode>}"
    )));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_option_values_cannot_consume_switches_or_publish_by_accident() {
    let root = fixture();
    let source = b"module desk; record Job { points: i64, }\nfn job_double(points: i64) -> i64 { points * 2 }\n";
    fs::write(root.join("app.spx"), source).unwrap();
    let switches = [
        "--sessions",
        "--new",
        "--verify-site",
        "--title",
        "--output",
        "-o",
        "--api",
        "--json",
        "--entity",
        "--rust-client",
        "--rust-api",
        "--read-only",
        "--graph",
        "--pin-projection",
    ];
    for option in ["--title", "--output", "-o"] {
        for next in switches.into_iter().map(Some).chain([None]) {
            let mut args = vec!["app.spx", option];
            args.extend(next);
            let out = webapp(&root, &args);
            assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
            assert!(out.stdout.is_empty(), "{args:?} {out:?}");
            assert!(
                out.stderr.starts_with(b"usage: semaprax webapp "),
                "{args:?} {out:?}"
            );
            unchanged(&root, source);
        }
    }

    let report = stable(
        &root,
        &["app.spx", "--title", "--api-notes", "--api"],
        &["app.spx", "--api"],
    );
    assert!(report.contains("GET|POST /api/<entity>"));
    unchanged(&root, source);
    let out = webapp(
        &root,
        &["app.spx", "--title", "--api-notes", "--output", "-out"],
    );
    assert!(out.status.success(), "{out:?}");
    let schema = fs::read_to_string(root.join("-out/schema.js")).unwrap();
    assert!(schema.contains(r#"title: "--api-notes""#));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_graph_preserves_main_free_source_revisions_and_constructor_identities() {
    let root = fixture();
    let tickets = include_str!("../../examples/webapp/tickets.spx");
    let identified = tickets
        .replace(
            "record TicketControls",
            "@id(\"desk.controls\")\nrecord TicketControls",
        )
        .replace(
            "fn ticket_controls",
            "@id(\"desk.build\")\nfn ticket_controls",
        );
    let graph = |source: &str| {
        fs::write(root.join("app.spx"), source).unwrap();
        let out = webapp(&root, &["app.spx", "--graph"]);
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        same_result(&out, &webapp(&root, &["--graph", "app.spx"]));
        let program = semaprax::parse(source, "app.spx").unwrap();
        let expected = semaprax::webapp::graph_json(&root.join("app.spx")).unwrap();
        assert_eq!(out.stdout, expected.as_bytes());
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["revision"], semaprax::graph::revision(&program));
        assert_eq!(doc["schema"], "semaprax.webapp.graph.v1");
        assert_eq!(doc["view"], json!({"kind":"library"}));
        assert_eq!(doc.get("entrypoint"), Some(&Value::Null));
        assert!(!expected.contains("spx.web.entry."));

        // An independently resolved executable must agree on every real
        // declaration, body, type fact, prelude and identity policy.
        let executable = format!("{source}\n@id(\"test.run\") fn main() -> i64 {{ 0 }}\n");
        let entered = semaprax::parse(&executable, "app.spx").unwrap();
        let executable_graph = semaprax::graph::to_json(&entered).unwrap();
        let mut reference: Value = serde_json::from_str(&executable_graph).unwrap();
        reference["nodes"]
            .as_array_mut()
            .unwrap()
            .retain(|n| n["id"] != "test.run");
        reference["node_schema"] = reference["schema"].take();
        for field in ["schema", "view", "entrypoint", "revision"] {
            reference[field] = doc[field].clone();
        }
        assert_eq!(reference, doc);
        fs::write(root.join("app.spx"), &executable).unwrap();
        let with_entry = webapp(&root, &["app.spx", "--graph"]);
        assert!(with_entry.status.success(), "{with_entry:?}");
        assert_eq!(with_entry.stdout, executable_graph.as_bytes());
        fs::write(root.join("app.spx"), source).unwrap();
        assert!(doc["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|node| node["name"] != "main"));
        unchanged(&root, source.as_bytes());
        doc
    };
    graph(include_str!("../../examples/webapp/workboard.spx"));
    let original = graph(tickets);
    let ordinary = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["graph", "app.spx"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(ordinary.status.code(), Some(1), "{ordinary:?}");
    assert!(ordinary.stdout.is_empty());
    assert!(String::from_utf8_lossy(&ordinary.stderr).contains("SPX-T105"));
    unchanged(&root, tickets.as_bytes());

    let named = graph(&identified);
    assert_ne!(original["revision"], named["revision"]);
    let nodes = named["nodes"].as_array().unwrap();
    let node = |name: &str| nodes.iter().find(|node| node["name"] == name).unwrap();
    let controls = node("TicketControls");
    let builder = node("ticket_controls");
    assert_eq!(controls["id"], "desk.controls");
    assert_eq!(builder["id"], "desk.build");
    assert_eq!(controls["persistent"], true);
    assert_eq!(builder["persistent"], true);
    let tail = &builder["body"]["tail"];
    assert_eq!(tail["kind"], "construct_record");
    assert_eq!(tail["record"], controls["id"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_graph_rejects_invalid_programs_and_mixed_options_without_publication() {
    let root = fixture();
    let tickets = include_str!("../../examples/webapp/tickets.spx");
    for (bad, code) in [
        (
            tickets.replace("\"multiline\"", "\"password\""),
            "SPX-WA102",
        ),
        (
            format!("{tickets}\nfn ticket_score() -> i64 {{ false }}\n"),
            "SPX-T103",
        ),
    ] {
        fs::write(root.join("app.spx"), &bad).unwrap();
        let out = webapp(&root, &["app.spx", "--graph"]);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty(), "{code}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(code),
            "{out:?}"
        );
        unchanged(&root, bad.as_bytes());
    }
    fs::write(root.join("app.spx"), tickets).unwrap();
    for extra in [
        &["--graph"][..],
        &["--api"],
        &["--json"],
        &["--api", "--json"],
        &["--rust-client"],
        &["--rust-api"],
        &["--read-only"],
        &["--entity", "ticket"],
        &["--title", "Desk"],
        &["-o", "out"],
        &["--output", "out"],
    ] {
        for args in [
            [&["app.spx", "--graph"][..], extra].concat(),
            [extra, &["--graph", "app.spx"]].concat(),
        ] {
            let out = webapp(&root, &args);
            assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
            assert!(out.stdout.is_empty() && !out.stderr.is_empty(), "{args:?}");
            unchanged(&root, tickets.as_bytes());
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_pinned_rust_clients_match_the_whole_application_before_selection() {
    use semaprax::webapp::{generate_with_options, ProjectionOptions};

    let root = fixture();
    let board = include_bytes!("../../examples/webapp/workboard.spx");
    let path = root.join("app.spx");
    fs::write(&path, board).unwrap();
    let source = source_digest(board);
    let pin = |options| {
        let app = generate_with_options(&path, &options).unwrap();
        let (_, suffix) = app.files[0]
            .1
            .rsplit_once("export const projectionDigest = ")
            .unwrap();
        serde_json::from_str::<String>(suffix.split_once(';').unwrap().0).unwrap()
    };
    let default = pin(ProjectionOptions::default());
    let title = "Planning 雪";
    let named = pin(ProjectionOptions::default().with_title(title).unwrap());
    assert_ne!(default, named);
    let plain = stable(
        &root,
        &["app.spx", "--rust-client"],
        &["--rust-client", "app.spx"],
    );
    assert!(!plain.contains("X-Semaprax-Projection") && !plain.contains(&default));

    for (options, expected, modules, writable) in [
        (&[][..], &default, &["member", "task"][..], true),
        (&["--entity", "task"][..], &default, &["task"][..], true),
        (
            &["--title", title][..],
            &named,
            &["member", "task"][..],
            true,
        ),
        (
            &["--read-only", "--title", title][..],
            &named,
            &["member", "task"][..],
            false,
        ),
        (
            &["--entity", "task", "--title", title, "--read-only"][..],
            &named,
            &["task"][..],
            false,
        ),
    ] {
        let first = [
            &["app.spx", "--rust-client", "--pin-projection"][..],
            options,
        ]
        .concat();
        let second = [options, &["--pin-projection", "--rust-client", "app.spx"]].concat();
        let rust = stable(&root, &first, &second);
        assert!(rust.contains(&source) && rust.contains(expected));
        assert!(rust.contains("X-Semaprax-Source") && rust.contains("X-Semaprax-Projection"));
        // The text inventory includes nested action modules in writable clients.
        let mut expected_modules = modules.to_vec();
        if writable {
            expected_modules.extend(["complete", "add_point", "add_points"]);
        }
        assert_eq!(entity_modules(&rust), expected_modules);
        assert_eq!(rust.contains("pub fn create("), writable);
        unchanged(&root, board);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_pinned_rust_clients_reject_conflicts_without_publication() {
    let root = fixture();
    let board = include_bytes!("../../examples/webapp/workboard.spx");
    fs::write(root.join("app.spx"), board).unwrap();
    for options in [
        &["--pin-projection"][..],
        &["--pin-projection", "--read-only"],
        &["--pin-projection", "--title", "Desk"],
        &["--pin-projection", "--api"],
        &["--pin-projection", "--api", "--json"],
        &["--pin-projection", "--rust-api"],
        &["--graph", "--pin-projection"],
        &["--rust-client", "--title", "Desk"],
        &["--rust-client", "--pin-projection", "--pin-projection"],
        &["--rust-client", "--pin-projection", "--api"],
        &["--rust-client", "--pin-projection", "--json"],
        &["--rust-client", "--pin-projection", "-o", "out"],
        &["--output", "out", "--pin-projection", "--rust-client"],
        &["--rust-client", "--entity", "--pin-projection"],
    ] {
        let args = [&["app.spx"][..], options].concat();
        let out = webapp(&root, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        assert!(out.stdout.is_empty() && !out.stderr.is_empty());
        unchanged(&root, board);
    }
    for (option, value, code) in [
        ("--title", "", "SPX-WA106"),
        ("--entity", "absent", "SPX-WA107"),
    ] {
        let args = [
            "app.spx",
            "--pin-projection",
            "--rust-client",
            option,
            value,
        ];
        let out = webapp(&root, &args);
        assert_eq!(out.status.code(), Some(1), "{args:?} {out:?}");
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(code),
            "{out:?}"
        );
        unchanged(&root, board);
    }
    fs::remove_dir_all(root).unwrap();
}

fn workboard_projection(root: &Path) -> semaprax::webapp::Projection {
    let source = root.join("workboard.spx");
    fs::write(
        &source,
        include_bytes!("../../examples/webapp/workboard.spx"),
    )
    .unwrap();
    semaprax::webapp::generate(&source).unwrap()
}

#[test]
fn webapp_output_checks_the_complete_manifest_before_creating_directories() {
    use semaprax::webapp::write;
    let root = fixture();
    let mut projection = workboard_projection(&root);
    let parent = root.join("absent");
    let output = parent.join("site");
    let original = projection.files.clone();
    for case in ["name", "order", "short", "long"] {
        projection.files.clone_from(&original);
        match case {
            "name" => projection.files[7].0 = "../escaped".into(),
            "order" => projection.files.swap(1, 2),
            "short" => drop(projection.files.pop()),
            "long" => projection.files.push(original[7].clone()),
            _ => unreachable!(),
        }
        let error = write(&output, &projection).unwrap_err();
        assert_eq!(error.code, "SPX-WA104", "{case}");
        assert!(!parent.exists(), "{case}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_output_preflights_late_entries_and_replaces_hard_links_without_truncating_aliases() {
    use semaprax::webapp::write;
    let root = fixture();
    let projection = workboard_projection(&root);
    let site = root.join("site");
    fs::create_dir(&site).unwrap();
    let unrelated = site.join("notes.txt");
    fs::write(&unrelated, "keep").unwrap();
    assert_eq!(write(&site, &projection).unwrap_err().code, "SPX-WA104");
    assert_eq!(fs::read_dir(&site).unwrap().count(), 1);
    fs::remove_file(&unrelated).unwrap();
    write(&site, &projection).unwrap();
    fs::write(&unrelated, "keep").unwrap();

    let first = site.join("schema.js");
    let previous = format!("{}old schema", semaprax::webapp::SCHEMA_HEADER);
    fs::write(&first, &previous).unwrap();
    let last = site.join("style.css");
    fs::remove_file(&last).unwrap();
    fs::create_dir(&last).unwrap();
    assert_eq!(write(&site, &projection).unwrap_err().code, "SPX-WA104");
    assert_eq!(fs::read_to_string(&first).unwrap(), previous);
    fs::remove_dir(&last).unwrap();

    fs::hard_link(&unrelated, &last).unwrap();
    write(&site, &projection).unwrap();
    assert_eq!(fs::read_to_string(&unrelated).unwrap(), "keep");
    for (name, text) in projection.files {
        assert_eq!(fs::read_to_string(site.join(name)).unwrap(), text);
    }
    assert_eq!(fs::read_dir(&site).unwrap().count(), 9);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_output_late_stage_collision_preserves_old_files_and_the_other_stage() {
    use semaprax::webapp::write;
    let root = fixture();
    let mut projection = workboard_projection(&root);
    let site = root.join("site");
    write(&site, &projection).unwrap();
    let original = projection.files.clone();
    for (_, text) in &mut projection.files {
        text.push_str("changed");
    }
    let stage = site.join(format!(".semaprax-webapp-{}-7.tmp", std::process::id()));
    fs::write(&stage, "other writer").unwrap();
    assert_eq!(write(&site, &projection).unwrap_err().code, "SPX-WA104");
    assert_eq!(fs::read_to_string(stage).unwrap(), "other writer");
    for (name, text) in original {
        assert_eq!(fs::read_to_string(site.join(name)).unwrap(), text);
    }
    assert_eq!(fs::read_dir(&site).unwrap().count(), 9);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn webapp_output_refuses_linked_root_schema_and_late_entries_before_writing() {
    use semaprax::webapp::write;
    use std::os::unix::fs::symlink;
    let root = fixture();
    let projection = workboard_projection(&root);
    let site = root.join("site");
    let linked = root.join("linked");
    fs::create_dir(&site).unwrap();
    symlink(&site, &linked).unwrap();
    for path in [linked.clone(), linked.join(""), linked.join(".")] {
        assert_eq!(write(&path, &projection).unwrap_err().code, "SPX-WA104");
    }
    assert_eq!(fs::read_dir(&site).unwrap().count(), 0);

    write(&site, &projection).unwrap();
    let previous = format!("{}old schema", semaprax::webapp::SCHEMA_HEADER);
    fs::write(site.join("schema.js"), &previous).unwrap();
    for name in ["schema.js", "style.css"] {
        let path = site.join(name);
        let target = root.join(name);
        fs::rename(&path, &target).unwrap();
        let original = fs::read(&target).unwrap();
        symlink(&target, &path).unwrap();
        assert_eq!(write(&site, &projection).unwrap_err().code, "SPX-WA104");
        assert_eq!(fs::read_link(&path).unwrap(), target);
        assert_eq!(fs::read(&target).unwrap(), original);
        assert_eq!(
            fs::read_to_string(site.join("schema.js")).unwrap(),
            previous
        );
        fs::remove_file(&path).unwrap();
        fs::rename(target, path).unwrap();
    }
    fs::remove_dir_all(root).unwrap();
}

fn assert_starter_refused(root: &Path, destination: &str) {
    let out = webapp(root, &["--new", destination]);
    assert_eq!(out.status.code(), Some(1), "{destination} {out:?}");
    assert!(out.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("SPX-WA104"),
        "{out:?}"
    );
}

#[test]
fn webapp_starter_creates_only_workboard_and_the_normal_projection_once() {
    let root = fixture();
    let out = webapp(&root, &["--new", "my board"]);
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    let board = root.join("my board");
    assert_eq!(fs::read_dir(&board).unwrap().count(), 4);
    assert_eq!(
        fs::read(board.join("workboard.spx")).unwrap(),
        include_bytes!("../../examples/webapp/workboard.spx")
    );
    for name in ["README.md", ".gitignore"] {
        let path = board.join(name);
        assert!(path.symlink_metadata().unwrap().is_file());
        assert!(!fs::read_to_string(path).unwrap().trim().is_empty());
    }
    let out = webapp(&board, &["workboard.spx", "-o", "normal"]);
    assert!(out.status.success(), "{out:?}");
    let normal = board.join("normal");
    let site = board.join("site");
    assert_eq!(fs::read_dir(&normal).unwrap().count(), 8);
    assert_eq!(fs::read_dir(&site).unwrap().count(), 8);
    for entry in fs::read_dir(&normal).unwrap() {
        let entry = entry.unwrap();
        let generated = site.join(entry.file_name());
        assert!(generated.symlink_metadata().unwrap().is_file());
        assert_eq!(
            fs::read(generated).unwrap(),
            fs::read(entry.path()).unwrap()
        );
    }
    fs::remove_dir_all(normal).unwrap();
    assert_starter_refused(&root, "my board");
    fs::write(board.join("workboard.spx"), "local edit").unwrap();
    assert_starter_refused(&root, "my board");
    assert_eq!(
        fs::read(board.join("workboard.spx")).unwrap(),
        b"local edit"
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_starter_requires_an_absent_destination_under_an_existing_parent() {
    let root = fixture();
    fs::create_dir(root.join("empty")).unwrap();
    fs::write(root.join("file"), "keep").unwrap();
    for destination in ["empty", "file", "missing/board"] {
        assert_starter_refused(&root, destination);
    }
    assert_eq!(fs::read_dir(root.join("empty")).unwrap().count(), 0);
    assert_eq!(fs::read(root.join("file")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_starter_rejects_mixed_modes_and_missing_or_flag_destinations() {
    let root = fixture();
    let source = include_bytes!("../../examples/webapp/workboard.spx");
    fs::write(root.join("app.spx"), source).unwrap();
    for args in [
        &["--new"][..],
        &["--new", ""],
        &["--new", "--api"],
        &["--new", "-o"],
        &["--new", "--new"],
        &["--new", "board", "app.spx"],
        &["--new", "board", "--api"],
        &["--new", "board", "--graph"],
        &["--new", "board", "--rust-client"],
        &["--new", "board", "--rust-api"],
        &["--new", "board", "--title", "Desk"],
        &["--new", "board", "--output", "out"],
        &["app.spx", "--new", "board"],
        &["app.spx", "--title", "--new"],
        &["app.spx", "-o", "--new"],
        &["app.spx", "--output", "--new"],
    ] {
        let out = webapp(&root, args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        assert!(out.stdout.is_empty());
        assert!(
            out.stderr.starts_with(b"usage: semaprax webapp "),
            "{out:?}"
        );
        unchanged(&root, source);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_session_management_is_absent_without_accounts() {
    let root = fixture();
    let source = include_bytes!("../../examples/webapp/tickets.spx");
    fs::write(root.join("app.spx"), source).unwrap();
    let out = webapp(&root, &["app.spx", "--api", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(doc["account"].is_null());
    for name in [
        "session",
        "sessions",
        "logout",
        "logout_all",
        "logout_others",
        "change_password",
    ] {
        assert!(doc["routes"].get(name).is_none());
    }
    assert!(doc["preconditions"]["session"].is_null());
    let out = webapp(&root, &["app.spx", "--api"]);
    assert!(out.status.success(), "{out:?}");
    let human = String::from_utf8(out.stdout).unwrap();
    assert!(!human.contains("/api/session/others"));
    assert!(!human.contains("/api/session/all"));
    assert!(!human.contains("/api/session/password"));
    unchanged(&root, source);
    fs::remove_dir_all(root).unwrap();
}
