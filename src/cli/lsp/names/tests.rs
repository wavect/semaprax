use super::*;
use std::cell::Cell;

thread_local! {
    static WORK: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

pub(super) fn record(bytes: usize) {
    let (files, scanned) = WORK.get();
    WORK.set((files + 1, scanned + bytes));
}

fn observe<T>(files: usize, bound: usize, request: impl FnOnce() -> T) -> T {
    WORK.set((0, 0));
    let answer = request();
    let (indexes, bytes) = WORK.get();
    assert_eq!(indexes, files);
    assert!(bytes > 0 && bytes <= bound, "{bytes} bytes for {bound}");
    answer
}

fn original_edits(source: &str, changes: &[Edit]) -> Vec<Value> {
    changes
        .iter()
        .map(|(r, new)| json!({"range": text::range(source, r.start, r.end), "newText": new}))
        .collect()
}

fn original_locations(project: &Project, places: &[editor::Place], declarations: bool) -> Value {
    places
        .iter()
        .filter(|place| declarations || !place.declares)
        .map(|place| {
            let source = project.source_named(&place.path).unwrap();
            json!({"uri": source.uri, "range": range(source, &place.range)})
        })
        .collect()
}

fn fixture() -> (Project, std::path::PathBuf) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|root| root.join("benchmarks/agent-task-comparison-v1/fixture"))
        .find(|root| root.join("semaprax.toml").is_file())
        .expect("checked-in LSP fixture for both CLI crates");
    let path = root.join("src/app.spx");
    let project = Project::load(&root, &path, |_| None).unwrap().unwrap();
    (project, path)
}

#[test]
fn checked_names_preserve_quoted_selection_order_and_versions() {
    let (project, path) = fixture();
    let mut checked = Checked::new();
    let app = project.source_at(&path).unwrap();
    let quoted = app.text.find("benchmark.add").unwrap();
    let at = app.text.find("add(19").unwrap();
    let total = project.sources.iter().map(|source| source.text.len()).sum();
    let revision = project.build(&mut checked).unwrap();
    let places = editor::places(&revision, &app.relative, quoted).unwrap();
    assert_eq!(places.len(), 6);
    for declaration in [false, true] {
        let expected = original_locations(&project, &places, declaration);
        for offset in [quoted, at] {
            let actual = observe(3, total, || {
                references(&project, &mut checked, &path, offset, declaration)
            });
            assert_eq!(actual.as_ref(), Some(&expected));
        }
    }
    let missing = [editor::Place {
        path: "absent".into(),
        range: 0..1,
        declares: true,
    }];
    assert_eq!(locations(&project, &missing, false), Some(json!([])));
    assert_eq!(locations(&project, &missing, true), None);

    let version = |uri: &str| {
        if uri == app.uri {
            json!(7)
        } else {
            Value::Null
        }
    };
    assert!(rename(&project, &mut checked, &path, quoted, "sum", Some(version)).is_err());
    let renamed = project
        .rename(&mut checked, &app.relative, at, "sum")
        .unwrap();
    assert_eq!(renamed.len(), 3);
    let mut changes = serde_json::Map::new();
    let mut documents = Vec::new();
    for file in &renamed {
        let source = project.source_named(&file.path).unwrap();
        let edits = original_edits(&source.text, &file.edits);
        documents.push(json!({"textDocument": {"uri": source.uri, "version": version(&source.uri)}, "edits": edits}));
        changes.insert(source.uri.clone(), Value::Array(edits));
    }
    for (client, expected) in [
        (None, json!({"changes": changes})),
        (Some(version), json!({"documentChanges": documents})),
    ] {
        let actual = observe(3, total, || {
            rename(&project, &mut checked, &path, at, "sum", client).unwrap()
        });
        assert_eq!(actual, expected);
    }
}

#[test]
fn local_names_follow_current_utf16_text_and_declaration_filter() {
    let uri = "file:///local.spx";
    for header in ["// é🙂\r\n", "// 👋🚀\n\r"] {
        let source =
            format!("{header}@id(\"one.main\") fn main() -> i64 {{ let part = 3; part + part }}");
        let at = source.find("part").unwrap();
        let places = editor::file_local(&source, at).unwrap();
        assert_eq!(places.len(), 3);
        for declaration in [false, true] {
            let expected: Value = places
                .iter()
                .skip(usize::from(!declaration))
                .map(|r| json!({"uri": uri, "range": text::range(&source, r.start, r.end)}))
                .collect();
            let actual = observe(1, source.len(), || {
                file_references(uri, &source, at, declaration)
            });
            assert_eq!(actual, Some(expected));
        }
        let changes = editor::rename_file_local(&source, at, "piece")
            .unwrap()
            .unwrap();
        let expected = original_edits(&source, &changes);
        let plain = observe(1, source.len(), || {
            rename_file(uri, &source, at, "piece", None::<fn(&str) -> Value>).unwrap()
        });
        assert_eq!(plain, json!({"changes": {(uri): expected}}));
        let bound = observe(1, source.len(), || {
            rename_file(uri, &source, at, "piece", Some(|_: &str| json!(19))).unwrap()
        });
        assert_eq!(
            bound,
            json!({"documentChanges": [{"textDocument": {"uri": uri, "version": 19}, "edits": expected}]})
        );
    }
}

#[test]
fn dense_names_scan_each_prefix_once_even_on_one_long_line() {
    let (mut project, _) = fixture();
    for segment in ["é🙂 name ", "é🙂\rname\r\n"] {
        let source = segment.repeat(512);
        project.sources[0].text.clone_from(&source);
        let mut places = Vec::new();
        let mut changes = Vec::new();
        for (start, _) in source.match_indices("name") {
            places.push(editor::Place {
                path: project.sources[0].relative.clone(),
                range: start..start + 4,
                declares: start < segment.len(),
            });
            changes.push((start..start + 4, "name: replacement".to_owned()));
        }
        // The old conversion starts both positions from byte zero for each name.
        let prefixes: usize = changes.iter().map(|(r, _)| r.start + r.end).sum();
        assert!(prefixes > 500 * source.len());
        let actual = observe(1, source.len(), || locations(&project, &places, true));
        assert_eq!(actual, Some(original_locations(&project, &places, true)));
        let actual = observe(1, source.len(), || edits(&source, &changes));
        assert_eq!(actual, original_edits(&source, &changes));
    }
}
