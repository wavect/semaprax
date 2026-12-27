//! Compare complete replies with the previous independent prefix walks.
use super::*;
use semaprax::ast::Span;

fn previous(d: &Diagnostic, source: &str, related: Option<(&str, &str)>) -> Value {
    let (a, b) = d.span.map_or((0, 0), |s| (s.start, s.end));
    let mut message = d.message.to_string();
    if let Some(help) = &d.help {
        message.push_str("\nhelp: ");
        message.push_str(help);
    }
    let mut value = json!({
        "range": text::range(source,a,b), "severity": if d.severity.is_error() {1} else {2},
        "code": d.code, "source":"semaprax", "message":message,
    });
    let locations = d
        .shown_related()
        .filter_map(|item| {
            let (uri, text) = related?;
            let range = text::range(text, item.span.start, item.span.end);
            Some(json!({"location":{"uri":uri,"range":range},"message":item.label}))
        })
        .collect::<Vec<_>>();
    if !locations.is_empty() {
        value["relatedInformation"] = Value::Array(locations);
    }
    value
}

#[test]
fn diagnostic_ranges_dense_unicode_single_pass_and_cap() {
    for count in [1, 16, 128, MAX_DIAGNOSTICS] {
        let unit = "é🙂e\u{301}";
        let source = format!("é\r\n中\r🙂\n{}", unit.repeat(count));
        let diagnostics = (0..count + 1)
            .map(|i| {
                let start = source.len() - unit.len() * i;
                let mut item = Diagnostic::warning(
                    "SPX-LINT001",
                    format!("item {i}"),
                    Span {
                        start,
                        end: start + 2,
                        line: 1,
                        column: 1,
                    },
                );
                item.help = Some("use 🙂".to_owned());
                item
            })
            .collect::<Vec<_>>();
        let mut file = Report::new("one", &source);
        for item in &diagnostics {
            file.push(item, |_| None);
        }
        let files = [file];
        let index = ranges(&files);
        let expected = diagnostics
            .iter()
            .take(MAX_DIAGNOSTICS)
            .map(|d| previous(d, &source, None))
            .collect::<Vec<_>>();
        assert_eq!(render(&files, &index, 0), expected);
        assert_eq!(index[0].scanned_bytes(), source.len());
        let prefixes: usize = diagnostics
            .iter()
            .take(MAX_DIAGNOSTICS)
            .map(|d| {
                let s = d.span.unwrap();
                s.start + s.end.min(source.len())
            })
            .sum();
        assert!(prefixes >= count * index[0].scanned_bytes());
        eprintln!(
            "OPT3308 {} rows prefix bytes {prefixes} -> {}",
            expected.len(),
            index[0].scanned_bytes()
        );
    }
    let source = "é\r\n中\r🙂\n";
    let mut diagnostics = (0..=source.len() + 1)
        .flat_map(|start| {
            [0, start, start + 1].map(|end| {
                Diagnostic::error(
                    "E",
                    "error",
                    Span {
                        start,
                        end,
                        line: 1,
                        column: 1,
                    },
                )
            })
        })
        .collect::<Vec<_>>();
    diagnostics.push(Diagnostic::io("E", "no span".to_owned()));
    let expected = diagnostics
        .iter()
        .map(|d| previous(d, source, None))
        .collect::<Vec<_>>();
    assert_eq!(rows(&diagnostics, "one", source, None), expected);
}

#[test]
fn diagnostic_ranges_related_share_the_target_and_follow_replacements() {
    let uri = "untitled:input";
    let mut server = Server::new(Vec::new());
    for (version, prefix) in [(1, ""), (2, "// é🙂\r\n//changed\n")] {
        let source = format!("{prefix}module demo;\n@id(\"demo.main\") fn main() -> i64 {{\n    let total: i64 =\n        false;\n    total\n}}\n");
        let Err(errors) = semaprax::check_with_diagnostics(&source, LABEL) else {
            panic!()
        };
        let [item] = errors.as_slice() else {
            panic!("{errors:?}")
        };
        let location = item.shown_related().next().unwrap();
        assert_eq!(location.path.as_deref(), Some(LABEL));
        server.store(uri, &json!({"version":version}), Some(&source));
        let same = previous(item, &source, Some((uri, &source)));
        assert_eq!(server.check(uri), vec![(uri.to_owned(), vec![same])]);
        assert_eq!(server.documents[uri].version, version);
        assert_eq!(
            rows(&errors, uri, &source, None),
            [previous(item, &source, None)]
        );

        // Route the actual secondary span from two consumers to one target
        // with a different UTF-16 position at the exact same byte offset.
        let target = "🙂\r\n".repeat(source.len());
        let mut files = [
            Report::new(uri, &source),
            Report::new("other", &source),
            Report::new("provider", &target),
        ];
        for file in &mut files[..2] {
            file.push(item, |_| Some(2));
        }
        let index = ranges(&files);
        assert!(index[2].scanned_bytes() > 0 && index[2].scanned_bytes() <= location.span.end);
        for i in [0, 1] {
            assert_eq!(
                render(&files, &index, i),
                [previous(item, &source, Some(("provider", &target)))]
            );
        }
        assert!(render(&files, &index, 2).is_empty());
    }
}

#[test]
fn diagnostic_ranges_checked_fixes_match_only_exact_rows_in_client_order() {
    let source = "module demo;\r\n@id(\"demo.main\") fn main() -> i64 {\r\n    let sign = \"🙂é\"; let _kept = 2; let spare = 3;\r\n    string_len(sign) + _kept\r\n}\r\n@id(\"demo.idle\") fn idle() -> i64 { let unused = 4; 0 }\r\n";
    let uri = "untitled:fixes";
    // A string literal rules out the scalar-only unused-binding proof
    // for main. Keep the Unicode rename and exercise an independent unused
    // binding in idle, where the proof does apply.
    // Only one candidate-validation pass. Both projections use those edits.
    let fixes = lint::file_fixes(LABEL, source, 0..source.len());
    assert_eq!(fixes.len(), 2);
    assert_ne!(fixes[0].finding().0, fixes[1].finding().0);
    let actions = Actions::new(source, &fixes);
    let mut given = vec![Value::Null];
    for fix in &fixes {
        let (code, start, end) = fix.finding();
        let range = text::range(source, start, end);
        let mut extra = range.clone();
        extra["extra"] = json!(true);
        given.extend([
            json!({"code":code,"range":range,"data":2}),
            json!({"code":"other","range":range}),
            json!({"code":code,"range":text::range(source,0,0)}),
            json!({"code":code,"range":extra}),
            json!({"code":code,"range":range,"data":1}),
        ]);
    }
    let expected: Value = fixes
        .iter()
        .map(|fix| {
            let (code, start, end) = fix.finding();
            let solved = given
                .iter()
                .filter(|row| {
                    row["code"] == code && row["range"] == text::range(source, start, end)
                })
                .collect::<Vec<_>>();
            assert_eq!(solved.len(), 2);
            let edits = fix.edits().map(|(start, end, new)| {
            json!({"range": text::range(source, start, end), "newText": new})
        }).collect::<Vec<_>>();
            json!({
                "title": fix.title(), "kind": "quickfix",
                "diagnostics": solved, "edit": {"changes": {uri: edits}}
            })
        })
        .collect();
    let scanned = actions.ranges.scanned_bytes();
    assert!(scanned > 0 && scanned <= source.len());
    assert_eq!(actions.render(uri, &Value::Array(given)), expected);
    assert!(actions
        .render(uri, &Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["diagnostics"] == json!([])));
    assert_eq!(actions.ranges.scanned_bytes(), scanned);
}
