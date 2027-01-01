use super::*;

#[test]
fn owned_inline_utf8_rejects_scalar_strings_and_out_of_context_literals() {
    for declaration in [
        r#"fn text() -> String { "hello" }"#,
        "fn text() -> String { other() }",
        r#"owned; fn text(input: String) -> String { "hello" }"#,
        r#"owned; fn text() -> Option<String> { None }"#,
        r#"owned; fn text() -> string { "hello" }"#,
        r#"owned; fn text() -> i64 { "hello" }"#,
        r#"owned; fn text() -> String { "hello"suffix }"#,
        r#"owned; fn text() -> String { b"hello" }"#,
        r#"owned; fn text() -> String { "hello"; other() }"#,
        r#"owned; fn text() -> String { other("hello") }"#,
        r#"owned; fn text() -> String { let x = 1; "hello" }"#,
        r#"owned; fn text() -> String { if true { "hello" } else { "bye" } }"#,
    ] {
        let host = format!("semaprax! {{ mod packet; {declaration} }}");
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn owned_inline_utf8_matches_direct_preview_with_binary_and_private_text() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Path::new(&path);
    let host = r#"semaprax! { mod packet; owned;
        private fn greeting() -> String { "雪🌍\n\0\"quoted\"" }
        fn text() -> String { greeting() }
        fn copy(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
    }"#;
    let source = r#"module inline.packet;

@id("packet.greeting")
fn greeting() -> string { "雪🌍\n\u{0}\"quoted\"" }

@id("packet.text")
fn text() -> string { greeting () }

@id("packet.copy")
fn copy(input: borrow Slice<u8>) -> Bytes { bytes_copy (input) }

@id("packet.main")
fn main() -> i64 { 0 }
"#;
    let mut command = Command::new(builder);
    command.env_clear().args([
        "preview-owned-utf8",
        "--stdin",
        "--diagnostic-json",
        "--export",
        "packet.copy",
        "--export",
        "packet.text",
    ]);
    let direct = run(command, source.as_bytes());
    assert!(
        direct.status.success() && direct.stderr.is_empty(),
        "{direct:?}"
    );
    let report: serde_json::Value = serde_json::from_slice(&direct.stdout).unwrap();
    assert_eq!(
        report["schema"],
        "semaprax.standalone-owned-utf8-rust-sdk-preview.v1"
    );
    assert_eq!(
        report["exports"],
        serde_json::json!([
            {"id":"packet.copy","signature":"pub fn spx_packet_dot_copy(&mut self,arg_0:&[u8])->Result<Vec<u8>,CallError>"},
            {"id":"packet.text","signature":"pub fn spx_packet_dot_text(&mut self)->Result<String,CallError>"}
        ])
    );
    for (args, expected) in [
        (SOURCE_PREVIEW, source.as_bytes()),
        (PREVIEW, direct.stdout.as_slice()),
    ] {
        let out = inline(args, host.as_bytes(), Some(builder));
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert_eq!(out.stdout, expected);
    }
    let unsupported = b"semaprax! { mod packet; owned; fn text(input: &str) -> String { string_from_str(input) } }";
    refused(inline(PREVIEW, unsupported, Some(builder)), "SPX-INLINE003");
}
