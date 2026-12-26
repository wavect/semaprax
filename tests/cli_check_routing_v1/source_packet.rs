//! Exercise the installed stdin route without a project, a main function or execution.
use crate::temp_dir::TempDir;
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn unpack(bytes: &[u8]) -> Output {
    invoke("unpack", bytes)
}

fn invoke(verb: &str, bytes: &[u8]) -> Output {
    let root = TempDir::new("source-packet");
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["source-packet", verb])
        .current_dir(root.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    root.close_empty()
        .expect("source-packet must leave no files");
    output
}

#[track_caller]
fn accepted(packet: &[u8], expected: &str) {
    let out = unpack(packet);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    assert_eq!(std::str::from_utf8(&out.stdout).unwrap(), expected);
}

#[track_caller]
fn refused(packet: &[u8]) {
    let out = unpack(packet);
    let prefix = String::from_utf8_lossy(&packet[..packet.len().min(160)]);
    assert_eq!(out.status.code(), Some(1), "{prefix}: {out:?}");
    assert!(out.stdout.is_empty(), "partial expansion: {out:?}");
    assert_eq!(out.stderr, b"source-packet: invalid i64v1 packet\n");
}

#[test]
fn independent_files_preserve_label_order_and_explicit_ids_without_main() {
    // IDs and names are local to each alternative. The order differs from sorted order.
    let packet = br#"["i64v1","garden.math",{
        "z_aux":[["old.delta","diff","x y","x - y"],
                 ["old.sample","sample","","diff(9, 2)"]],
        "\u00412":[["old.delta","diff","x y","if x > y { x - y } else { y - x }"]]
    }]"#;
    let first = r#"module garden.math;

@id("old.delta")
fn diff(x: i64, y: i64) -> i64
{
    x - y
}

@id("old.sample")
fn sample() -> i64
{
    diff(9, 2)
}
"#;
    let second = r#"module garden.math;

@id("old.delta")
fn diff(x: i64, y: i64) -> i64
{
    if x > y { x - y } else { y - x }
}
"#;
    let quoted = |source: &str| serde_json::to_string(source).unwrap();
    let expected = format!(r#"{{"z_aux":{},"A2":{}}}"#, quoted(first), quoted(second));
    accepted(packet, &expected);
    let compact = invoke("pack", expected.as_bytes());
    assert_eq!(compact.status.code(), Some(0), "{compact:?}");
    assert!(compact.stderr.is_empty());
    assert_eq!(compact.stdout, br#"["i64v1","garden.math",{"z_aux":[["old.delta","diff","x y","x - y"],["old.sample","sample","","diff(9, 2)"]],"A2":[["old.delta","diff","x y","if x > y { x - y } else { y - x }"]]}]"#);
    accepted(&compact.stdout, &expected);
}

#[test]
fn a_bad_second_file_never_publishes_the_first() {
    for tail in [
        r#""\u0061":[["id","f","","1"]]"#, // duplicate decoded label a
        r#""bad/path":[["id","f","","1"]]"#,
        r#""b":[["id","f","","1"],["id","g","","2"]]"#,
        r#""b":[["id","f","","1"],["other","f","","2"]]"#,
        r#""b":[["id","f","x x","x"]]"#,
        r#""b":[["id","f","x","x == 2"]]"#,
        r#""b":[["id","f","x","x+1"]]"#,
        r#""b":[["id","f","x","x +"]]"#,
        r#""b":[["id","f","","missing(1)"]]"#,
        r#""b":[["id","f","","1 // hidden"]]"#,
        r#""b":[["id","f","","1 } fn extra() -> i64 { 2"]]"#,
        r#""b":[["id","f","","1\n}"]]"#,
        r#""b":[["id","f","",1]]"#,
        r#""b":[["id","f","","1","extra"]]"#,
    ] {
        let packet = format!(r#"["i64v1","m",{{"a":[["id","f","","1"]],{tail}}}]"#);
        refused(packet.as_bytes());
    }
}

#[test]
fn envelope_and_wire_bounds_are_checked_before_publication() {
    let input = br#"["i64v1","m",{"a":[["id","f","","1"]]}]"#;
    let output = r#"{"a":"module m;\n\n@id(\"id\")\nfn f() -> i64\n{\n    1\n}\n"}"#;
    let mut padded = input.to_vec();
    padded.resize(65_536, b' ');
    accepted(&padded, output);
    padded.push(b' ');
    refused(&padded);
    refused(&[input.as_slice(), b"{}"].concat());
    refused(br#"["i64v2","m",{"a":[["id","f","","1"]]}]"#);
    refused(br#"["i64v1","m",{}]"#);
    refused(b"\xff");
    refused(b"");
    // Stay well below the byte cap while stressing structural limits.
    let deep = format!("{}1{}", "(".repeat(1024), ")".repeat(1024));
    let chain = vec!["1"; 512].join(" + ");
    for body in [deep, chain] {
        let packet = serde_json::json!(["i64v1", "m", {"a": [["id", "f", "", body]]}]);
        refused(packet.to_string().as_bytes());
    }
}

#[test]
fn source_and_encoded_output_have_separate_expansion_limits() {
    let source = "module ;\n\n@id(\"id\")\nfn f() -> i64\n{\n    1\n}\n";
    let module = "m".repeat(8192 - source.len());
    let file = source.replacen("module ;", &format!("module {module};"), 1);
    let packet = |name: &str, count: usize| {
        let files = (0..count)
            .map(|i| format!(r#""a{i}":[["id","f","","1"]]"#))
            .collect::<Vec<_>>()
            .join(",");
        format!(r#"["i64v1","{name}",{{{files}}}]"#)
    };
    let expected = serde_json::json!({"a0": file}).to_string();
    accepted(packet(&module, 1).as_bytes(), &expected);
    refused(packet(&format!("{module}m"), 1).as_bytes());
    // Eight 8192-byte files fit the raw source cap exactly. JSON framing exceeds it.
    refused(packet(&module, 8).as_bytes());
    refused(packet(&module, 9).as_bytes());
}

#[track_caller]
fn refuses_sources(input: &[u8]) {
    let result = invoke("pack", input);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(result.stdout.is_empty(), "partial packet: {result:?}");
    assert_eq!(result.stderr, b"source-packet: invalid i64v1 sources\n");
}

#[test]
fn packing_never_normalizes_or_drops_the_second_file() {
    let file = "module m;\n\n@id(\"m.f\")\nfn f(x: i64) -> i64\n{\n    x + 1\n}\n";
    let quoted = serde_json::to_string(file).unwrap();
    for changed in [
        file.replacen("module m;", "module n;", 1),
        file.replace("x + 1", "x+1"),
        file.replace("x + 1", "unknown(x)"),
        file.replace("x + 1", "x == 1"),
        file.replace("x + 1", "x + 1 // explanation"),
        file.replace("x: i64", "x: bool"),
        file.replace("@id(\"m.f\")\n", ""),
        file.replace('\n', "\r\n"),
        file.trim_end().to_owned(),
        format!("{file}\n"),
        format!("{}{}", " ".repeat(8192), file),
    ] {
        let other = serde_json::to_string(&changed).unwrap();
        refuses_sources(format!(r#"{{"a":{quoted},"b":{other}}}"#).as_bytes());
    }
    refuses_sources(format!(r#"{{"a":{quoted},"\u0061":{quoted}}}"#).as_bytes());
    for bytes in [b"{}".as_slice(), b"[]", b"{\"a\":1}", b"\xff", b""] {
        refuses_sources(bytes);
    }
}

#[test]
fn packing_checks_the_wire_and_source_limits_separately() {
    let template = "module ;\n\n@id(\"id\")\nfn f() -> i64\n{\n    1\n}\n";
    let module = "a".repeat(8192 - template.len());
    let input = |m: &str| {
        serde_json::json!({"a": template.replace("module ;", &format!("module {m};"))}).to_string()
    };
    let expected = input(&module);
    let mut padded = expected.as_bytes().to_vec();
    padded.resize(65_536, b' ');
    let out = invoke("pack", &padded);
    assert!(out.status.success() && out.stderr.is_empty());
    accepted(&out.stdout, &expected);
    padded.push(b' ');
    refuses_sources(&padded);
    refuses_sources(input(&format!("{module}b")).as_bytes());
}

#[track_caller]
fn text1_pack(input: &[u8]) -> Vec<u8> {
    let output = invoke("pack", input);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    output.stdout
}

#[test]
fn text1_preserves_effects_contracts_and_arbitrary_text_in_wire_order() {
    let source = include_str!("../../examples/effects.spx");
    let broken = "MoDuLe Mixed.Case;\r\n// é🙂e\u{301} ~A ~~\r\nfn broken( {";
    let quote = |s: &str| serde_json::to_string(s).unwrap();
    let files = format!(
        r#"{{"z_A":{},"A2":{},"a2":"","last":"module ~"}}"#,
        quote(source),
        quote(broken)
    );
    let request = format!(r#"["text1",{files}]"#);
    let packet = text1_pack(request.as_bytes());
    assert!(packet.starts_with(br#"["text1",{"z_A":"~A"#));
    assert!(packet.ends_with(br#""a2":"","last":"~A~~"}]"#));
    assert!(packet.len() < request.len());
    accepted(&packet, &files);
    // Without explicit opt-in this map still goes to the scalar-source codec.
    refuses_sources(files.as_bytes());
}

#[test]
fn text1_rejects_bad_envelopes_and_noncanonical_second_files_atomically() {
    for input in [
        br#"["text1",{}]"#.as_slice(),
        br#"["text1",{"a":"","\u0061":""}]"#,
        br#"["text1",{"a":"","bad/path":""}]"#,
        br#"["text1",{"a":"","b":null}]"#,
        br#"["text1",{"a":""},0]"#,
        br#"["text1",{"a":""}]{}"#,
    ] {
        refuses_sources(input);
        refused(input);
    }
    for bad in ["module ", "~", "~g", "~!", "~🙂", "~A~"] {
        let packet = format!(r#"["text1",{{"a":"~A","b":"{bad}"}}]"#);
        refused(packet.as_bytes());
    }
    let literal = br#"["text1",{"a":"~A~g~"}]"#;
    let packed = text1_pack(literal);
    assert_eq!(packed, br#"["text1",{"a":"~~A~~g~~"}]"#);
    accepted(&packed, r#"{"a":"~A~g~"}"#);
}

#[test]
fn text1_limits_original_utf8_bytes_and_input_independently() {
    let file = "é".repeat(4096);
    let packet = |s: &str| format!(r#"["text1",{{"a":"","b":"{s}"}}]"#);
    let mut padded = packet(&file).into_bytes();
    padded.resize(65_536, b' ');
    assert_eq!(text1_pack(&padded), packet(&file).as_bytes());
    accepted(&padded, &format!(r#"{{"a":"","b":"{file}"}}"#));
    padded.push(b' ');
    refuses_sources(&padded);
    refused(&padded);
    let over = packet(&format!("{file}x"));
    refuses_sources(over.as_bytes());
    refused(over.as_bytes());

    // A compact second file crosses the decoded limit by exactly one byte.
    let codes = "~A".repeat(1170);
    let original = "module ".repeat(1170);
    accepted(
        packet(&format!("{codes}xx")).as_bytes(),
        &format!(r#"{{"a":"","b":"{original}xx"}}"#),
    );
    refused(packet(&format!("{codes}xxx")).as_bytes());
}

#[test]
fn text1_response_limits_include_json_framing_in_both_directions() {
    let files = |body: &str, count: usize, tail: &str| {
        let fields = (0..count)
            .map(|i| {
                let extra = if i + 1 == count { tail } else { "" };
                format!(r#""a{i}":"{body}{extra}""#)
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{{fields}}}")
    };
    let tagged = |map: String| format!(r#"["text1",{map}]"#);

    // Eight 8183-byte sources leave seven bytes after the map framing.
    let expand = |tail| tagged(files(&"~A".repeat(1169), 8, tail));
    let expected = files(&"module ".repeat(1169), 8, "xxxxxxx");
    assert_eq!(expected.len(), 65_536);
    accepted(expand("xxxxxxx").as_bytes(), &expected);
    refused(expand("xxxxxxxx").as_bytes());

    // The escaped file can exceed 8192 bytes when its original fits.
    let envelope = tagged(files("", 4, "")).len();
    let n = (65_536 - envelope) / 8;
    let tail = "x".repeat(65_536 - envelope - n * 8);
    let request = |suffix| tagged(files(&"~".repeat(n), 4, suffix));
    let expected = tagged(files(&"~~".repeat(n), 4, &tail));
    assert_eq!(expected.len(), 65_536);
    assert!(n + tail.len() < 8192);
    assert_eq!(text1_pack(request(&tail).as_bytes()), expected.as_bytes());
    refuses_sources(request(&format!("{tail}x")).as_bytes());
}
