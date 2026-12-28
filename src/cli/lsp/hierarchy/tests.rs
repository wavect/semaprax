//! Saved single-range conversions for complete response comparisons.
use super::super::features::EXTENT_VISITS;
use super::*;

fn previous_item(calls: &Calls, id: &str) -> Option<Value> {
    let f = calls.functions.get(id)?;
    let (uri, source) = calls.files.get(f.file)?;
    let name = source.get(f.name.0..f.name.1)?;
    Some(json!({
        "name": name, "kind": f.kind, "detail": id, "uri": uri,
        "range": text::range(source, f.whole.0, f.whole.1),
        "selectionRange": text::range(source, f.name.0, f.name.1),
        "data": {"id": id},
    }))
}

fn previous_neighbors(calls: &Calls, id: &str, incoming: bool) -> Option<Value> {
    calls.functions.get(id)?;
    let mut groups = BTreeMap::<&str, Vec<Value>>::new();
    for call in &calls.calls {
        let (root, other) = if incoming {
            (&call.target, &call.caller)
        } else {
            (&call.caller, &call.target)
        };
        if root == id {
            let (_, source) = calls.files.get(calls.functions.get(&call.caller)?.file)?;
            groups
                .entry(other)
                .or_default()
                .push(text::range(source, call.at.0, call.at.1));
        }
    }
    let mut rows = Vec::new();
    for (other, spans) in groups {
        let item = previous_item(calls, other)?;
        rows.push(if incoming {
            json!({"from": item, "fromRanges": spans})
        } else {
            json!({"to": item, "fromRanges": spans})
        });
    }
    Some(Value::Array(rows))
}

fn previous_references(calls: &Calls, id: &str, declaration: bool) -> Option<Value> {
    let function = calls.functions.get(id)?;
    let mut places = Vec::new();
    for (file, place, target) in &calls.names {
        let (uri, source) = calls.files.get(*file)?;
        let declares = (*file, *place) == (function.file, function.name);
        let quoted = source.get(place.0..place.1)?.starts_with('"');
        if target == id && !quoted && (declaration || !declares) {
            places.push((file, place, uri, source));
        }
    }
    places.sort_unstable();
    Some(places.into_iter().map(|(_, place, uri, source)| {
        json!({"uri": uri, "range": text::range(source, place.0, place.1)})
    }).collect())
}

#[test]
fn caller_spans_and_peer_items_use_their_own_files_and_order() {
    let a = "é🙂\r\nα lead()\rcall call";
    let b = "\"target\"\n🌒é work()\r\nlead";
    let first = a.find("call").unwrap();
    let last = a.rfind("call").unwrap();
    let name = a.find("lead").unwrap();
    let work = b.find("work").unwrap();
    let back = b.find("lead").unwrap();
    let forward = |start: usize| json!({"caller":"lead","target":"target","doc":0,"start":start,"end":start+4});
    let rows = json!({
        "functions": [
            {"id":"lead","doc":0,"name_start":name,"name_end":name+4,"start":1,"end":a.len()},
            {"id":"target","doc":1,"owner":"Vehicle","name_start":work,"name_end":work+4,"start":work,"end":b.len()}
        ],
        "imports": [{"doc":0,"target":"target","start":first,"end":first+4}],
        "identities": [{"doc":1,"target":"target","start":0,"end":8}],
        "calls": [forward(last),forward(first),forward(last),
            {"caller":"target","target":"lead","doc":1,"start":back,"end":back+4}]
    });
    EXTENT_VISITS.set(0);
    let calls = Calls::collect(
        vec![
            ("file:///z".into(), a.into()),
            ("file:///a".into(), b.into()),
        ],
        &rows,
    )
    .unwrap();
    assert_eq!(EXTENT_VISITS.get(), 0, "Project rows carry their own spans");
    for (uri, offset, id) in [
        ("file:///a", 0, "target"),
        ("file:///z", name + 4, "lead"),
        ("file:///z", last, "target"),
    ] {
        assert_eq!(
            calls.prepare(uri, offset),
            Some(json!([previous_item(&calls, id).unwrap()]))
        );
        for flag in [true, false] {
            assert_eq!(
                calls.references(uri, offset, flag),
                previous_references(&calls, id, flag)
            );
            SCANS.set((0, 0));
            assert_eq!(
                calls.neighbors(id, flag),
                previous_neighbors(&calls, id, flag)
            );
            let expected = match (flag, id) {
                (true, "target") => (1, a.len()),
                (true, "lead") => (1, b.len()),
                _ => (2, a.len() + b.len()),
            };
            assert_eq!(SCANS.get(), expected);
        }
    }
    assert_eq!(
        calls
            .references("file:///a", 0, false)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(calls.prepare("file:///z", 0), None);
}

#[test]
fn dense_edges_items_and_references_scan_one_long_line_once_per_request() {
    for count in [32, 256] {
        let mut source = format!("root\r\n{}", "🌙é".repeat(512));
        let mut calls = Calls {
            files: vec![],
            functions: BTreeMap::new(),
            calls: vec![],
            names: vec![(0, (0, 4), "root".into())],
        };
        for i in 0..count {
            let name = format!("peer{i}");
            let start = source.len();
            source.push_str(&name);
            let end = source.len();
            source.push_str(" root");
            let at = (end + 1, source.len());
            calls.functions.insert(
                name.clone(),
                Function {
                    file: 0,
                    name: (start, end),
                    whole: (start, at.1),
                    kind: 12,
                },
            );
            calls.names.push((0, at, "root".into()));
            calls.calls.push(Call {
                caller: "root".into(),
                target: name.clone(),
                at: (start, end),
            });
            calls.calls.push(Call {
                caller: name,
                target: "root".into(),
                at,
            });
        }
        let bytes = source.len();
        calls.functions.insert(
            "root".into(),
            Function {
                file: 0,
                name: (0, 4),
                whole: (0, bytes),
                kind: 12,
            },
        );
        calls.files.push(("untitled:scan".into(), source));
        for incoming in [true, false] {
            let expected = previous_neighbors(&calls, "root", incoming);
            SCANS.set((0, 0));
            assert_eq!(calls.neighbors("root", incoming), expected);
            assert_eq!(SCANS.get(), (1, bytes));
        }
        let expected = previous_references(&calls, "root", false);
        SCANS.set((0, 0));
        assert_eq!(calls.references("untitled:scan", 0, false), expected);
        assert_eq!(SCANS.get(), (1, bytes));
    }
}

#[test]
fn stale_ids_missing_files_and_unusual_offsets_keep_the_original_fallbacks() {
    let uri = "untitled:edits";
    let source =
        "module lab;\n@id(\"leaf\") fn leaf()->i64 { 2 }\n@id(\"main\") fn main()->i64 { leaf() }";
    let mut calls = Calls::of_document(uri, source).unwrap();
    let changed = source.replace("\"leaf\"", "\"new_leaf\"");
    let edited = Calls::of_document(uri, &changed).unwrap();
    assert_eq!(edited.neighbors("leaf", true), None);
    assert_eq!(edited.neighbors("new_leaf", false), Some(json!([])));
    assert_eq!(
        calls.neighbors("leaf", true),
        previous_neighbors(&calls, "leaf", true)
    );
    calls.files[0].1.push_str("\ré\r\n🙃");
    let len = calls.files[0].1.len();
    for at in [(len - 3, len - 2), (len - 5, len - 4), (len + 1, 1)] {
        calls.calls[0].at = at;
        assert_eq!(
            calls.neighbors("main", false),
            previous_neighbors(&calls, "main", false)
        );
    }
    // Incoming needs the caller's file only, even when the target's own
    // declaration is unavailable. Outgoing must be able to render the item.
    calls.functions.get_mut("leaf").unwrap().file = 2;
    assert!(calls.neighbors("leaf", true).is_some());
    assert_eq!(calls.neighbors("main", false), None);
    assert_eq!(
        calls.prepare(uri, source.find("fn leaf").unwrap() + 3),
        None
    );
    calls.names.push((2, (0, 1), "other".into()));
    assert_eq!(
        calls.references(uri, source.find("fn main").unwrap() + 3, true),
        None
    );
}

fn compare_extents(source: &str, rows: &Value) -> (usize, usize) {
    let uri = "untitled:extents";
    let files = || vec![(uri.to_owned(), source.to_owned())];
    let program = semaprax::parse(source, "editor.spx").unwrap();
    EXTENT_VISITS.set(0);
    let old = Calls::collect_with(files(), rows, Some(|at| extent(&program, at))).unwrap();
    let before = EXTENT_VISITS.replace(0);
    let new = Calls::collect(files(), rows).unwrap();
    let after = EXTENT_VISITS.get();
    assert_eq!(old.names, new.names);
    assert_eq!(old.functions.len(), new.functions.len());
    for (id, function) in &old.functions {
        let offset = function.name.0;
        assert_eq!(new.functions[id].whole, function.whole);
        let prepared = old.prepare(uri, offset);
        if function.kind != 23 {
            assert_eq!(prepared, Some(json!([previous_item(&old, id).unwrap()])));
        }
        assert_eq!(new.prepare(uri, offset), prepared);
        for flag in [false, true] {
            if function.kind != 23 {
                assert_eq!(
                    new.references(uri, offset, flag),
                    previous_references(&old, id, flag)
                );
            } else {
                assert_eq!(new.references(uri, offset, flag), None);
            }
            assert_eq!(new.neighbors(id, flag), previous_neighbors(&old, id, flag));
        }
    }
    (before, after)
}

#[test]
fn standalone_call_extents_visit_each_declaration_once() {
    use std::fmt::Write;
    for n in [1usize, 16, 128, 512] {
        let mut source = String::from("module lab;\r\n");
        for i in 0..n {
            let body = if i == 0 { "1" } else { "f0()" };
            let name = if i + 1 == n {
                "main".to_owned()
            } else {
                format!("f{i}")
            };
            write!(
                source,
                "@id(\"lab.f{i}\") fn {name}() -> i64 {{ {body} }} // é🙂\r\n"
            )
            .unwrap();
        }
        let rows = semaprax::editor_sites::symbols(&source, None).unwrap();
        assert_eq!(rows["functions"].as_array().unwrap().len(), n);
        assert_eq!(rows["calls"].as_array().unwrap().len(), n - 1);
        let (before, after) = compare_extents(&source, &rows);
        assert_eq!((before, after), (n * (n + 1) / 2, n));
        eprintln!("OPT3328 functions={n} extent visits={before}->{after} index keys={n} (excludes parsing, checking, tree operations and output)");
    }
}

#[test]
fn standalone_call_extents_preserve_method_record_and_missing_spans() {
    let source = r#"module lab;
// é🙂
@id("lab.r") record R { @id("r.n") n: i64, }
@id("lab.c") class C {
    @id("c.value") value: i64,
    @id("c.get") fn get(self: C) -> i64 { self.value }
}
@id("lab.main") fn main() -> i64 { let text = "é🙂"; let c = C { value: 3 }; c.get() }
"#;
    let mut rows = semaprax::editor_sites::symbols(source, None).unwrap();
    assert_eq!(rows["calls"][0]["target"], "c.get");
    assert_eq!(compare_extents(source, &rows), (5, 4));
    // Standalone symbols omit records. Exercise the collector's caller-only
    // row directly, without inventing invariant support in the checked API.
    let at = source.find("record R").unwrap() + "record ".len();
    rows["records"] = json!([{"id":"lab.r", "start":at, "end":at+1}]);
    assert_eq!(compare_extents(source, &rows), (7, 4));
    rows["records"][0]["start"] = json!(at + 1);
    let files = || vec![("untitled:missing".into(), source.into())];
    let program = semaprax::parse(source, "editor.spx").unwrap();
    assert!(Calls::collect_with(files(), &rows, Some(|at| extent(&program, at))).is_none());
    assert!(Calls::collect(files(), &rows).is_none());
}
