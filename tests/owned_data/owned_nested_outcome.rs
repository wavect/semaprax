//! Proper tagged nested success/error, exact physical settlement, and partial failure.
#[path = "owned_nested_outcome/boundaries.rs"]
mod boundaries;

use semaprax::interpreter::{self, InterpreterOptions};
use std::process::Command;
const SOURCE: &str = include_str!("../fixtures/owned-nested-outcome.spx");
fn directory(label: &str) -> crate::temp_dir::TempDir {
    crate::temp_dir::TempDir::new(label)
}
fn source(body: &str, helpers: &str) -> String {
    format!(
        "{}{helpers}@id(\"app.main\") fn main()->i64 {{{body}}}",
        SOURCE.split("@id(\"app.main\")").next().unwrap()
    )
}

#[test]
fn nested_outcome_borrow_forward_move_and_error_settle_on_three_backends() {
    for (label,source) in [("success",SOURCE.to_owned()),("error-only",source("let rejected=Outcome::Error{code:42,offset:0usize,field:0};finish(forward(rejected))",""))] {
  let root=directory(label);let path=root.join("app.spx");std::fs::write(&path,&source).unwrap();let ast=semaprax::check(&source,&path).unwrap();
  for _ in 0..3 {let result=interpreter::interpret(&path,"app.main",&[],&InterpreterOptions::default()).unwrap();interpreter::verify_envelope(&result.envelope).unwrap();assert!(result.returned,"{}",result.envelope);let wire:serde_json::Value=serde_json::from_str(&result.envelope).unwrap();assert_eq!(wire["payload"]["outcome"]["value"],"42");}
  super::owned_collection_outcome::run_native(&ast,&root);super::owned_collection_outcome::run_strict_wasm(&ast,&root);
 }
}

#[test]
fn nested_outcome_partial_record_staging_callee_and_postcondition_keep_first_failure() {
    let helpers = r#"
@id("n.boom") fn boom()->i64 {9223372036854775807+1}
@id("n.consume") fn consume(value:own Outcome,marker:i64)->i64 {boom()}
@id("n.guard") fn guard(value:own Outcome)->Outcome ensures false {value}
"#;
    for (label,body) in [
  ("partial", "let items=vec_push<string>(vec_with_capacity<string>(1usize),\"kept\");let unpublished=Outcome::Ready{value:Payload{items:items,config:Config{label:\"prefix\",seed:boom()},bytes:bytes_zeroed(3usize)}};0"),
  ("staging", "let value=make(true);consume(value,boom())"),
  ("callee", "let value=make(true);consume(value,1)"),
  ("postcondition", "let value=make(true);let unpublished=guard(value);0"),
 ] {
  let source=source(body,helpers);let root=directory(label);let path=root.join("app.spx");std::fs::write(&path,&source).unwrap();let ast=semaprax::check(&source,&path).unwrap();
  let contract=label=="postcondition";let domain=if contract{"semaprax.contract.v1"}else{"semaprax.arithmetic.v1"};let code=if contract{2}else{1};
  for _ in 0..3 {let result=interpreter::interpret(&path,"app.main",&[],&InterpreterOptions::default()).unwrap();assert!(!result.returned,"{}",result.envelope);interpreter::verify_envelope(&result.envelope).unwrap();assert!(result.envelope.contains(&format!("\"domain_id\":\"{domain}\"")));assert!(result.envelope.contains(&format!("\"code\":{code}")));}
  super::nested_collection_record::failure::native_failure(&ast,&root,domain,code);
  let wasm=semaprax::wasm::emit_module(&ast).unwrap();wasmparser::Validator::new().validate_all(&wasm).unwrap();let module=root.join("app.wasm");std::fs::write(&module,wasm).unwrap();
  std::fs::write(root.join("strict-host.cjs"),include_str!("owned_leaf_vec/host.js")).unwrap();
  let output=Command::new("node").current_dir(root.path()).arg("strict-host.cjs").arg(module.file_name().unwrap()).args([if contract{"10"}else{"1"},"0","prefix-failure"]).output().unwrap();assert!(output.status.success(),"{label}: {}",String::from_utf8_lossy(&output.stderr));
 }
}

#[test]
fn nested_outcome_error_case_never_constructs_a_dummy_record() {
    let source = source(
        "let value=Outcome::Error{code:42,offset:0usize,field:0};finish(forward(value))",
        "",
    );
    let root = directory("allocation-free-error");
    let ast = semaprax::check(&source, "error.spx").unwrap();
    // Abort even unsuccessful attempts to fabricate a dummy record.
    crate::settlement::outcome(&root, &semaprax::codegen::emit_c(&ast).unwrap(), Some(0));
    super::owned_collection_outcome::run_strict_wasm(&ast, &root);
}
