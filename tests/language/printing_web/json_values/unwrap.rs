use super::{fails, format, formatted, graph, parse, prints, Path};

#[test]
fn unwrap_passes_the_final_diagnostic_byte_to_the_contract() {
    let path = Path::new("json.spx");
    let key = "é at byte 777 (line 1, column 2) at byte 888 (line";
    let prefix = format!(r#"{{"{key}":1, "#);
    let duplicate = format!(r#"{prefix}"\u00e9{}":2}}"#, &key['é'.len_utf8()..]);
    let reason = format!("the key \"{key}\" stands twice in one object");
    let mut returned = String::from(
        "module app.json;\n\nfn show(text: string) {\n    match json_parse(text) { \
         Ok(v) => println(v), Err(e) => println(e), }\n}\n\nfn main() {\n",
    );
    let mut expected = String::new();
    for (text, reason, before) in [
        (duplicate.as_str(), reason.as_str(), prefix.as_str()),
        (
            r#""é"#,
            "expected `\"`, as the text that starts at byte 0 is open",
            r#""é"#,
        ),
        ("[1,]", "expected a value", "[1,"),
    ] {
        let byte = before.len();
        let column = before.chars().count() + 1;
        let source = format!(
            "module app.json;\n\nfn main() {{\n    let v = json_parse({text:?}).unwrap();\n    println(v);\n}}\n"
        );
        let short = formatted(&source, path).unwrap();
        assert_eq!(formatted(&short, path).unwrap(), short);
        let mut program = parse(&source, path).unwrap();
        semaprax::write_main_identity(&mut program);
        let again = parse(&short, path).unwrap();
        assert_eq!(
            graph::to_json(&again).unwrap(),
            graph::to_json(&program).unwrap()
        );
        let full = format::canonical(&again);
        assert_eq!(format::canonical(&parse(&full, path).unwrap()), full);
        fails(
            &short,
            ["`requires` precondition was false", "requires"],
            "semaprax.contract.v1 1",
        );

        // The failure status alone does not expose the argument. In a separate
        // expanded copy, accept only the exact (byte, false) pair. json_must
        // then returns its otherwise unreachable null sentinel.
        let guard = "requires is_valid_json";
        assert_eq!(full.matches(guard).count(), 1);
        let probe = full.replace(guard, &format!("requires !is_valid_json && byte == {byte}"));
        prints(&probe, 0, "null\n");

        returned.push_str(&format!("    show({text:?});\n"));
        expected.push_str(&format!("{reason} at byte {byte} (line 1, column {column})\n"));
    }
    returned.push_str(
        r#"    let v = json_parse("\"é at byte 777 (line\"").unwrap();
    println(v);
}
"#,
    );
    expected.push_str("\"é at byte 777 (line\"\n");
    prints(&returned, 0, &expected);
}
