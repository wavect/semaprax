//! Resolved class calls retain precise source tokens across nested receivers,
//! inherited calls, overrides, and unrelated methods with the same spelling.
use super::{invoke_args, projection, site_digest};
use serde_json::json;

const SOURCE: &str = r#"module editor.methods;
// 😀 other.get() and [spx:other.get] are prose.
@id("base") class Base {
    @id("base.value") value: i64,
    @id("base.get") fn get(self: Base) -> i64 { self.value }
    @id("base.step") fn step(self: Base) -> Base { Base { value: self.value + 1 } }
}
@id("child") class Child : Base {
    @id("child.extra") extra: i64,
    @id("child.get") fn get(self: Child) -> i64 { super.get() + self.extra }
    @id("child.total") fn total(self: Child) -> i64 { self.get() + self.step().get() }
}
@id("other") class Other {
    @id("other.count") count: i64,
    @id("other.get") fn get(self: Other) -> i64 { self.count }
}
@id("app.main") fn main() -> i64 {
    let child = Child { value: 1, extra: 2 };
    let other = Other { count: 3 };
    child.total() + other.get() + child.get() + other.get()
}
"#;

fn refuse(args: &[&str], source: &str) {
    let out = invoke_args(args, source.as_bytes());
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty());
}

#[test]
fn editor_buffer_at_batch_keeps_method_owners_and_override_flags() {
    let offsets = ["super.get", "child.get()", "get(self: Other)"]
        .map(|needle| (SOURCE.find(needle).unwrap() + needle.find("get").unwrap()).to_string());
    let args = ["at-batch", &offsets[0], &offsets[1], &offsets[2]];
    let hits = projection(&args, SOURCE);
    for (i, owner) in ["base", "child", "other"].iter().enumerate() {
        let single = projection(&["at", &offsets[i]], SOURCE);
        assert_eq!(hits["matches"][i], single["match"]);
        assert_eq!(hits["matches"][i]["function"]["owner"], *owner);
        assert_eq!(hits["matches"][i]["function"]["renamable"], i == 2);
    }
}

#[test]
fn same_name_uses_and_super_are_bound_to_actual_owners() {
    let report = projection(&["symbols"], SOURCE);
    let at = |offset: usize| projection(&["at", &offset.to_string()], SOURCE)["match"].clone();
    assert_eq!(report["functions"].as_array().unwrap().len(), 6);
    let sites = report["calls"].as_array().unwrap();
    let expected = [
        "base.get",
        "child.get",
        "base.step",
        "base.get",
        "child.total",
        "other.get",
        "child.get",
        "other.get",
    ];
    assert_eq!(sites.len(), expected.len());
    for (site, id) in sites.iter().zip(expected) {
        let start = site["start"].as_u64().unwrap() as usize;
        let end = site["end"].as_u64().unwrap() as usize;
        let (owner, name) = id.split_once('.').unwrap();
        assert_eq!(&SOURCE[start..end], name);
        assert_eq!(site["target"], id);
        let hit = at(start + 1);
        assert_eq!(hit["function"]["owner"], owner);
        assert_eq!(hit["function"]["id"], id);
        assert_eq!(hit["call"], *site);
        assert_eq!(
            hit["function"]["renamable"],
            !matches!(id, "base.get" | "child.get")
        );
    }
    let at_decl = at(SOURCE.find("get(self: Other)").unwrap());
    assert!(at_decl["call"].is_null());
    assert_eq!(at_decl["uses"], 2);
    assert_eq!(at_decl["function"]["id"], "other.get");
    assert!(at(SOURCE.find("get()").unwrap()).is_null());
    assert!(at(SOURCE.find("super.get").unwrap()).is_null());
    refuse(&["symbols"], &SOURCE.replace("@id(\"base.get\") ", ""));
    refuse(
        &["symbols"],
        &SOURCE.replace("other.get() +", "other.missing() +"),
    );
}

#[test]
fn grouped_calls_use_the_same_nested_and_inherited_tokens() {
    let incoming = projection(&["calls", "base.get", "incoming", "4096"], SOURCE);
    let outgoing = projection(&["calls", "child.total", "outgoing", "4096"], SOURCE);
    let calls = projection(&["symbols"], SOURCE);
    let span = |i: usize| json!([calls["calls"][i]["start"], calls["calls"][i]["end"]]);
    assert_eq!(
        incoming["groups"],
        json!([
            {"id":"child.get","sites":[span(0)]},
            {"id":"child.total","sites":[span(3)]}
        ])
    );
    assert_eq!(
        outgoing["groups"],
        json!([
            {"id":"child.get","sites":[span(1)]},
            {"id":"base.step","sites":[span(2)]},
            {"id":"base.get","sites":[span(3)]}
        ])
    );
    assert_eq!(outgoing["sites"], 3);
    assert!(outgoing["next"].is_null());
    refuse(&["calls", "child.total", "outgoing", "1"], SOURCE);
}

#[test]
fn method_preview_rechecks_unrelated_bindings_and_refuses_override_hazards() {
    let source = SOURCE.replace('\n', "\r\n");
    let result = projection(&["rename", "other.get", "read_count"], &source);
    let edits = result["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 3);
    let mut candidate = source.clone();
    for edit in edits.iter().rev() {
        let range =
            edit["start"].as_u64().unwrap() as usize..edit["end"].as_u64().unwrap() as usize;
        assert_eq!(&source[range.clone()], "get");
        candidate.replace_range(range, "read_count");
    }
    assert!(candidate.contains("// 😀 other.get() and [spx:other.get]"));
    assert!(candidate.contains("@id(\"other.get\") fn read_count"));
    assert!(candidate.contains("child.get() + other.read_count()"));
    assert_eq!(result["candidate_sha256"], site_digest(&candidate));
    let before = projection(&["symbols"], &source);
    let changed = projection(&["symbols"], &candidate);
    let edges = |doc: &serde_json::Value| {
        doc["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| json!([row["caller"], row["target"]]))
            .collect::<Vec<_>>()
    };
    assert_eq!(edges(&before), edges(&changed));
    for (id, name) in [
        ("child.get", "fresh"),
        ("base.get", "fresh"),
        ("other.get", "get"),
        ("child.total", "get"),
        ("base.step", "total"),
        ("child.total", "step"),
        ("other.get", "main"),
        ("other.get", "with-hyphen"),
    ] {
        refuse(&["rename", id, name], &source);
    }
}
