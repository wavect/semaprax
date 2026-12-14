//! Same admitted source on interpreter and the strict existing Core-Wasm host.
const SOURCE: &str = r#"@id("contract.inspect") fn inspect(text:string)->bool {string_len(text)==2}
@id("contract.run") fn run(fail_pre:bool,fail_post:bool)->i64
 requires {let required=bytes_zeroed(2usize);let moved=required;byte_len(bytes_as_slice(moved))==2usize && !fail_pre}
 ensures {let checked=bytes_zeroed(3usize);let text="ok";let moved=text;inspect(moved) && byte_len(bytes_as_slice(checked))==3usize && !fail_post}
 ensures result==29 {
 let body="body";
 let mut index=0;
 while index<1 {index=index+1;if index==1 {return string_len(body)+25;};0}
 29
}
@id("app.main") fn main()->i64 {run(false,false)}
"#;
fn interpret(source: &str, value: i64, code: Option<u32>) {
    let fixture = crate::temp_dir::TempDir::new("contract-owners");
    let path = fixture.join("case.spx");
    std::fs::write(&path, format!("{}{}", super::DECLARATION, source)).unwrap();
    // The helper's owned String signature selects the documented explicit
    // internal-strings route; ordinary Interpreter v1 must remain closed.
    let legacy =
        semaprax::interpreter::interpret(&path, "app.main", &[], &Default::default()).unwrap_err();
    assert!(legacy
        .iter()
        .any(|error| error.code == "SPX-F102" && error.message.contains("unsupported_callee")));
    for _ in 0..3 {
        let observed = semaprax::interpreter::internal_strings::interpret(
            &path,
            "app.main",
            &[],
            &Default::default(),
        )
        .unwrap();
        semaprax::interpreter::internal_strings::verify_envelope(&observed.envelope).unwrap();
        semaprax::interpreter::internal_strings::verify_envelope_against_source(
            &observed.envelope,
            &path,
        )
        .unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&observed.envelope).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        if let Some(code) = code {
            assert!(!observed.returned);
            assert_eq!(outcome["status"]["domain_id"], "semaprax.contract.v1");
            assert_eq!(outcome["status"]["code"], code);
        } else {
            assert!(observed.returned);
            assert_eq!(outcome["value"], value.to_string());
        }
    }
}
#[test]
fn fresh_contract_aliases_consume_locals_settle_on_refusal_and_reenter_without_owners() {
    // The existing host verifies empty vectors/iterators/payloads and equal
    // physical copy/drop counts on every invocation, including failed calls.
    interpret(SOURCE, 29, None);
    super::run_wasm(SOURCE, 0, 29, "none");
    for (call, code) in [("run(true,false)", 1), ("run(false,true)", 2)] {
        let failed = SOURCE.replace("run(false,false)", call);
        interpret(&failed, 0, Some(code));
        // Core Wasm preserves distinct requires (9) and ensures (10) statuses.
        super::run_wasm(&failed, 8 + code, 0, "none");
    }
    interpret(SOURCE, 29, None);
    super::run_wasm(SOURCE, 0, 29, "none");
}
