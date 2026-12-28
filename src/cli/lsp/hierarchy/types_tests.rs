//! Preserve the previous single-root projection and per-item UTF-16 conversions
//! as the oracle on inputs with no decoys or escaped IDs.
use super::*;
use std::collections::BTreeSet;

fn previous(texts: &[Text<'_>], project: bool, id: &str, want: Types) -> Option<Value> {
    let near = |id: &str| -> Option<Vec<(Text<'_>, Value)>> {
        let quoted = Value::from(id).to_string();
        let named = texts.iter().filter(|(_, source)| source.contains(&quoted));
        let rows = named.map(|text| {
            let row = match project {
                true => neighborhood::checked(text.1, id),
                false => neighborhood::project(text.1, id),
            };
            Some((*text, row?))
        });
        rows.collect()
    };
    let item = |id: &str| -> Option<Value> {
        let near = near(id)?;
        let ((uri, source), row) = near.iter().find(|(_, row)| !row["nodes"][id].is_null())?;
        let node = &row["nodes"][id];
        let kind = match node["kind"].as_str()? {
            "class" => 5,
            "record" => 23,
            "protocol" => 11,
            _ => return None,
        };
        let name = bytes(node, "start", "end")?;
        let program = semaprax::parse(source, "editor.spx").ok()?;
        let whole = extent(&program, name.0)?;
        let text = node["name"].as_str()?;
        Some(self::item(
            uri,
            |a, b| text::range(source, a, b),
            id,
            text,
            kind,
            whole,
            name,
        ))
    };
    let root = item(id)?;
    let mut ids = BTreeSet::new();
    for (_, row) in &near(id)? {
        let (own, other) = match want {
            Types::Prepare => return Some(json!([root])),
            Types::Super => {
                ids.extend(row["parent"].as_str().map(str::to_owned));
                ("receiver", "protocol")
            }
            Types::Sub => {
                let children = row["children"].as_array()?.iter();
                ids.extend(children.filter_map(Value::as_str).map(str::to_owned));
                ("protocol", "receiver")
            }
        };
        for binding in row["implementations"].as_array()? {
            if binding[own] == id {
                ids.insert(binding[other].as_str()?.to_owned());
            }
        }
    }
    let rows = ids.iter().map(|id| item(id));
    rows.collect::<Option<Vec<_>>>().map(Value::Array)
}

fn measured(texts: &[Text<'_>], project: bool, root: &str, want: Types, scanned: usize) -> Value {
    let expected = previous(texts, project, root, want).unwrap();
    neighborhood::PARSES.set(0);
    neighborhood::TABLES.set(0);
    SCANS.set((0, 0));
    let actual = types(texts, project, root, want).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(neighborhood::PARSES.get(), texts.len());
    assert_eq!(neighborhood::TABLES.get(), texts.len());
    let (files, bytes) = SCANS.get();
    assert_eq!(files, scanned);
    assert!(bytes <= texts.iter().map(|(_, text)| text.len()).sum::<usize>());
    actual
}

const BASE: &str = r#"module family.base;
@id("family.animal") class Animal { @id("family.legs") legs: i64, }
@id("family.dog") class Dog : Animal { @id("family.age") age: i64, }
@id("family.base.run") fn run() -> i64 { 0 }
"#;

#[test]
fn type_dense_fanout_collects_once_and_scans_each_output_file_once() {
    use std::fmt::Write as _;
    let mut app = String::from(
        "module family.app;\r\nuse type @id(\"family.animal\") from family.base as Animal;\r\n",
    );
    writeln!(app, "// {}\r", "🙂é".repeat(1024)).unwrap();
    for i in (0..32).rev() {
        writeln!(
            app,
            "@id(\"family.cat{i}\") class Cat{i} : Animal {{ @id(\"family.lives{i}\") lives: i64, }}\r"
        )
        .unwrap();
    }
    app.push_str("@id(\"family.main\") fn main() -> i64 { 0 }\n");
    let texts = [
        ("file:///app.spx", app.as_str()),
        ("file:///base.spx", BASE),
    ];
    let below = measured(&texts, true, "family.animal", Types::Sub, 2);
    assert_eq!(below.as_array().unwrap().len(), 33);
    measured(&texts, true, "family.cat7", Types::Super, 1);
    measured(&texts, true, "family.cat7", Types::Prepare, 1);
    assert_eq!(
        measured(&texts, true, "family.cat7", Types::Sub, 0),
        json!([])
    );
}

#[test]
fn type_protocol_and_record_items_match_admitted_single_root_queries() {
    let source = r#"module shapes;
@id("shapes.point") record Point { @id("shapes.point.a") a: i64, }
@id("shapes.read") protocol Read {
    @id("shapes.read.get") fn get(self: Self) -> i64;
}
@id("shapes.point.read") impl "shapes.read" for "shapes.point" {
    "shapes.read.get" = "shapes.point.get";
}
@id("shapes.point.get") fn left(point: Point) -> i64 { point.a }
@id("shapes.main") fn main() -> i64 { left(Point { a: 2 }) }
"#;
    let texts = [("file:///shapes.spx", source)];
    measured(&texts, false, "shapes.read", Types::Sub, 1);
    measured(&texts, false, "shapes.point", Types::Super, 1);
    for id in [
        "shapes.read.get",
        "shapes.point.get",
        "shapes.point.read",
        "stale",
    ] {
        assert!(types(&texts, false, id, Types::Prepare).is_none());
    }
    let invalid = source.replace("point.a", "point.missing");
    assert!(types(
        &[("file:///invalid.spx", &invalid)],
        false,
        "shapes.point",
        Types::Prepare
    )
    .is_none());
}

#[test]
fn type_refusals_are_scoped_to_the_root_and_the_requested_peers() {
    // The missing explicit function ID makes this a refused projection.
    let bad = r#"module family.bad;
use type @id("family.dog") from family.base as Dog;
fn other() -> i64 { 0 }
"#;
    let base = ("file:///base.spx", BASE);
    let texts = [base, ("file:///bad.spx", bad)];
    assert!(types(&texts, true, "family.dog", Types::Prepare).is_none());
    assert!(types(&texts, true, "family.animal", Types::Sub).is_none());
    measured(&texts, true, "family.animal", Types::Prepare, 1);
    let big = format!("module other;\n// {}\n", "x".repeat(256 * 1024));
    let alone = types(&[base], true, "family.animal", Types::Sub).unwrap();
    let with_big = |source: &str| {
        types(
            &[base, ("file:///other.spx", source)],
            true,
            "family.animal",
            Types::Sub,
        )
    };
    assert_eq!(with_big(&big), Some(alone.clone()));
    assert_eq!(with_big(&format!(r#"{big}// "a\\b""#)), Some(alone));
    assert!(with_big(&format!(r#"{big}// "family.\u{{64}}og""#)).is_none());
    assert!(with_big(&format!("{big}// \"family.dog\"")).is_none());
}

#[test]
fn type_escaped_declarations_and_imports_select_the_same_checked_neighbors() {
    // The Project canonicalizer writes the decoded spelling. Exercise the
    // parsed identity boundary directly on synthetic module slices. Keep
    // each affected name on a following line so the UTF-16 ranges agree.
    let app = r#"module family.app;
use type @id("family.animal") from family.base as Animal;
@id("family.cat") class Cat : Animal { @id("family.lives") lives: i64, }
@id("family.main") fn main() -> i64 { 0 }
"#;
    let base = BASE.replace(") class Animal", ")\nclass Animal");
    let plain = [
        ("file:///app.spx", app),
        ("file:///base.spx", base.as_str()),
    ];
    let escaped = r"family.\u{61}nimal";
    let imported = app.replace("family.animal", escaped);
    let declared = base.replace("family.animal", escaped);
    let texts = [
        (plain[0].0, imported.as_str()),
        (plain[1].0, declared.as_str()),
    ];
    for (root, want) in [
        ("family.animal", Types::Prepare),
        ("family.animal", Types::Sub),
        ("family.cat", Types::Super),
    ] {
        let expected = previous(&plain, true, root, want).unwrap();
        assert_eq!(types(&texts, true, root, want), Some(expected));
    }
}
