use super::{invoke_args, projection, site_digest};
use serde_json::{json, Value};

const SOURCE: &str = r#"module shapes;
// 🧭 names are independent of stable IDs
@id("p") record Point { @id("p.a") a: i64, }
@id("q") record Other { @id("q.b") b: i64, }
@id("measure") protocol Measure {
    @id("measure.second") fn second(self: Self) -> i64;
    @id("measure.first") fn first(self: Self) -> i64;
}
@id("read") protocol Read {
    @id("read.get") fn get(self: Self) -> i64;
}
@id("q.measure") impl "measure" for "q" {
    "measure.second" = "q.two";
    "measure.first" = "q.one";
}
@id("p.measure") impl "measure" for "p" {
    "measure.second" = "p.two";
    "measure.first" = "p.one";
}
@id("p.read") impl "read" for "p" {
    "read.get" = "p.one";
}
@id("p.one") fn left(point: Point) -> i64 { point.a }
@id("p.two") fn right(point: Point) -> i64 { point.a + 1 }
@id("q.one") fn third(other: Other) -> i64 { other.b }
@id("q.two") fn fourth(other: Other) -> i64 { other.b + 1 }
@id("main") fn main() -> i64 { left(Point { a: 2 }) }
"#;

const CLASSES: &str = r#"module family;
@id("base") class Base { @id("base.x") x: i64, }
@id("middle") class Middle : Base { @id("middle.y") y: i64, }
@id("leaf") class Leaf : Middle { @id("leaf.z") z: i64, }
@id("another") class Another : Base { @id("another.w") w: i64, }
@id("main") fn main() -> i64 { 0 }
"#;

fn query(source: &str, id: &str) -> Value {
    let report = projection(&["hierarchy", id, "65536"], source);
    assert_eq!(report["schema"], "semaprax.hierarchy.v1");
    assert_eq!(report["root"], id);
    assert!(report["nodes"].get(id).is_some());
    for node in report["nodes"].as_object().unwrap().values() {
        let text = slice(source, node);
        if node["kind"] == "implementation" {
            assert!(node["name"].is_null() && text.starts_with("impl ") && text.ends_with('}'));
        } else {
            assert_eq!(node["name"], text);
        }
    }
    report
}

fn slice<'a>(source: &'a str, row: &Value) -> &'a str {
    let start = row["start"].as_u64().unwrap() as usize;
    let end = row["end"].as_u64().unwrap() as usize;
    &source[start..end]
}

fn ids(report: &Value) -> Vec<&str> {
    report["implementations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect()
}

#[test]
fn protocol_and_receiver_queries_join_only_the_checked_pairs() {
    let source = SOURCE.replace('\n', "\r\n");
    let protocol = query(&source, "measure");
    assert_eq!(ids(&protocol), ["p.measure", "q.measure"]);
    assert!(protocol["nodes"].get("read").is_none());
    let receiver = query(&source, "p");
    assert_eq!(ids(&receiver), ["p.measure", "p.read"]);
    assert!(receiver["nodes"].get("q").is_none());
    assert_eq!(
        receiver["implementations"][0],
        protocol["implementations"][0]
    );
    let program = semaprax::parse(&source, "editor.spx").unwrap();
    let facts = semaprax::static_protocol::facts(&program).unwrap();
    for row in protocol["implementations"].as_array().unwrap() {
        let fact = facts["implementations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == row["id"])
            .unwrap();
        assert_eq!(row["protocol"], fact["protocol_id"]);
        assert_eq!(row["receiver"], fact["receiver_id"]);
        let members = row["members"].as_array().unwrap();
        assert_eq!(members.len(), 2);
        for (i, member) in members.iter().enumerate() {
            assert_eq!(member["method"], fact["members"][i]["method_id"]);
            assert_eq!(member["function"], fact["members"][i]["function_id"]);
            assert_eq!(
                slice(&source, member),
                format!("{} = {};", member["method"], member["function"])
            );
        }
    }
}

#[test]
fn selectors_filter_members_without_dropping_shared_functions() {
    let method = query(SOURCE, "measure.first");
    assert_eq!(ids(&method), ["p.measure", "q.measure"]);
    assert!(method["nodes"].get("measure.second").is_none());
    assert!(method["nodes"].get("p.two").is_none());
    for row in method["implementations"].as_array().unwrap() {
        assert_eq!(row["members"].as_array().unwrap().len(), 1);
        assert_eq!(row["members"][0]["method"], "measure.first");
    }
    let function = query(SOURCE, "p.one");
    assert_eq!(ids(&function), ["p.measure", "p.read"]);
    assert!(function["nodes"].get("p.two").is_none());
    assert_eq!(
        function["implementations"][1]["members"][0]["method"],
        "read.get"
    );
    let implementation = query(SOURCE, "p.measure");
    assert_eq!(ids(&implementation), ["p.measure"]);
    assert_eq!(
        implementation["implementations"][0]["members"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let unrelated = query(SOURCE, "main");
    assert!(ids(&unrelated).is_empty());
    assert_eq!(unrelated["nodes"].as_object().unwrap().len(), 1);
}

#[test]
fn classes_show_only_direct_neighbors_in_stable_order() {
    let base = query(CLASSES, "base");
    assert!(base["parent"].is_null());
    assert_eq!(base["children"], json!(["another", "middle"]));
    assert!(base["nodes"].get("leaf").is_none());
    let middle = query(CLASSES, "middle");
    assert_eq!(middle["parent"], "base");
    assert_eq!(middle["children"], json!(["leaf"]));
    let leaf = query(CLASSES, "leaf");
    assert_eq!(leaf["parent"], "middle");
    assert_eq!(leaf["children"], json!([]));
    assert!(leaf["nodes"].get("base").is_none());
    assert!(ids(&leaf).is_empty());
}

fn refused(source: &[u8], args: &[&str], code: i32) {
    let out = invoke_args(args, source);
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    assert!(out.stdout.is_empty());
    assert!(!out.stderr.is_empty());
}

#[test]
fn budget_includes_lf_and_exact_source_binding_tracks_drift() {
    let first = invoke_args(&["hierarchy", "p.one", "65536"], SOURCE.as_bytes());
    assert!(first.status.success());
    assert!(first.stdout.ends_with(b"\n"));
    let n = first.stdout.len();
    let exact = invoke_args(&["hierarchy", "p.one", &n.to_string()], SOURCE.as_bytes());
    assert!(exact.status.success());
    assert_eq!(first.stdout, exact.stdout);
    refused(
        SOURCE.as_bytes(),
        &["hierarchy", "p.one", &(n - 1).to_string()],
        1,
    );
    let changed = SOURCE.replace("left(", "fetch(");
    let previous: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(previous["source_sha256"], site_digest(SOURCE));
    assert_ne!(previous["source_sha256"], site_digest(&changed));
    let renamed = query(&changed, "p.one");
    assert_eq!(renamed["nodes"]["p.one"]["name"], "fetch");
    assert_eq!(
        renamed["implementations"],
        previous["projection"]["implementations"]
    );
}

#[test]
fn refuse_invalid_programs_ambiguous_ids_or_unknown_selectors_atomically() {
    let args = ["hierarchy", "measure", "65536"];
    for invalid in [
        SOURCE.replace("p.two\"", "p.one\""),
        SOURCE.replace("fn right(point: Point)", "fn right(point: Other)"),
        SOURCE.replace("@id(\"q.measure\")", "@id(\"p.measure\")"),
        SOURCE.replace("point.a + 1", "unknown()"),
    ] {
        refused(invalid.as_bytes(), &args, 1);
    }
    for id in ["unknown", "Measure", "p.a"] {
        refused(SOURCE.as_bytes(), &["hierarchy", id, "4096"], 1);
    }
    let host = r#"module demo;
@id("token.type") resource Token { @id("token.drop") drop import "host.dispose"; }
@id("host.interface") interface Host permits {} {
    @id("host.dispose") import fn dispose(token: own Token) -> unit effects {} failure infallible consumes token always;
}
@id("main") fn main() -> i64 { 0 }
"#;
    refused(host.as_bytes(), &["hierarchy", "host.interface", "4096"], 1);
    refused(
        CLASSES
            .replace("Leaf : Middle", "Leaf : Missing")
            .as_bytes(),
        &["hierarchy", "base", "4096"],
        1,
    );
    refused(b"\xff", &args, 1);
    refused(&vec![b' '; 256 * 1024 + 1], &args, 1);
    for size in ["0", "+20", "16777217"] {
        refused(SOURCE.as_bytes(), &["hierarchy", "p", size], 2);
    }
    refused(SOURCE.as_bytes(), &["hierarchy", "p"], 2);
}
