//! Helpers that return `Vec<string>` inside loop bodies: the interpreter,
//! native C11 and Core Wasm agree and settle every iteration's vector.
use super::HOST;
use semaprax::{format, graph, interpreter, wasm};
use std::process::Command;

const HELPERS: &str = r#"module app.loop_calls;
@id("calls.words") fn words(line:borrow str)->Vec<string> {
 let bytes=str_as_bytes(line);
 let length=byte_len(bytes);
 let mut out=vec_with_capacity<string>(8usize);
 let mut from=0usize;
 let mut at=0usize;
 while at<length {
  let byte=match byte_get(bytes,at) {Option::Some{value:found}=>found,Option::None{}=>0u8,};
  if byte==32u8 {
   let word=byte_range(bytes,from,at);
   out=vec_push<string>(out,string_from_utf8(word));
   from=at+1usize;
   0
  } else {0};
  at=at+1usize;
  0
 }
 let last=byte_range(bytes,from,length);
 vec_push<string>(out,string_from_utf8(last))
}
@id("calls.make") fn make(count:i64)->Vec<string> requires count<4 {
 let mut out=vec_with_capacity<string>(4usize);
 let mut i=0;
 while i<count { out=vec_push<string>(out,"item"); i=i+1; 0 }
 out
}
@id("calls.size") fn size(items:borrow Vec<string>)->i64 {
 let mut total=0;
 let mut i=0usize;
 while i<vec_len<string>(items) {
  let text=vec_str_at(items,i);
  total=total+str_len_bytes(text);
  i=i+1usize;
  0
 }
 total
}
"#;

fn source(body: &str) -> String {
    format!("{HELPERS}@id(\"app.main\") fn main()->i64 {{\n{body}\n}}\n")
}

/// Runs `body` on every engine; `failure` is the normalized status and the
/// private Core Wasm token of the same outcome.
fn run(body: &str, failure: Option<(&str, u32, &str)>) {
    let root = crate::temp_dir::TempDir::new("loop-calls");
    let path = root.join("app.spx");
    std::fs::write(&path, source(body)).unwrap();
    let ast = semaprax::check(&source(body), &path).expect("admitted loop call");
    let result = interpreter::interpret(&path, "app.main", &[], &Default::default()).unwrap();
    let wire: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
    let outcome = &wire["payload"]["outcome"];
    if let Some((domain, code, _)) = failure {
        assert_eq!(outcome["status"]["domain_id"], domain);
        assert_eq!(outcome["status"]["code"], code);
        super::super::nested_collection_record::failure::native_failure(&ast, &root, domain, code);
    } else {
        assert_eq!(outcome["value"], "42", "{}", result.envelope);
        super::super::owned_collection_outcome::run_native(&ast, &root);
    }
    let module = root.join("app.wasm");
    std::fs::write(&module, wasm::emit_module(&ast).unwrap()).unwrap();
    let (status, value) = failure.map_or(("0", "42"), |(_, _, token)| (token, "0"));
    let output = Command::new("node")
        .arg(HOST)
        .arg(&module)
        .args([status, value, "none"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

const LINES: &str = r#" let mut round=0;
 let mut total=0;
 while round<20 {
  let parts=words(str"ab cde f");
  let ignored=make(2);
  total=total+size(parts);
  round=round+1;
  0
 }
 if total==120 {42}else{0}"#;

#[test]
fn string_vector_results_settle_every_iteration_on_every_engine() {
    run(LINES, None);
    // Nested loops, a joined `if` result, a renewed local vector, and an early
    // `break` while the iteration still owns its vector.
    run(
        r#" let mut total=0;
 let mut outer=0;
 while outer<3 {
  let left=make(outer);
  let mut inner=0;
  while inner<2 {
   let mut right=if inner==0 {make(1)} else {make(3)};
   right=vec_push<string>(right,"xy");
   total=total+size(right);
   inner=inner+1;
   0
  }
  outer=outer+1;
  total=total+size(left);
  if outer==2 {break;}
  0
 }
 if total==44 {42}else{0}"#,
        None,
    );
}

#[test]
fn string_vector_loop_call_failures_settle_live_vectors_and_agree() {
    run(
        " let mut round=1;\n while round<9 {\n  let kept=make(2);\n  let next=make(round);\n  round=round+1;\n  0\n }\n 42",
        Some(("semaprax.contract.v1", 1, "9")),
    );
    run(
        " let mut total=0;\n while total<9 {\n  let kept=make(2);\n  let text=vec_str_at(kept,2usize);\n  total=total+str_len_bytes(text);\n  0\n }\n 42",
        Some(("semaprax.vec.v1", 2, "14")),
    );
}

#[test]
fn string_vector_loop_calls_round_trip_with_equal_graphs() {
    let ast = semaprax::check(&source(LINES), "loop-calls.spx").unwrap();
    let canonical = format::canonical(&ast);
    let again = semaprax::check(&canonical, "loop-calls.spx").unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(
        graph::to_json(&ast).unwrap(),
        graph::to_json(&again).unwrap()
    );
}

#[test]
fn neighbouring_vector_loop_calls_stay_refused() {
    for (helper, body, code) in [
        // Other vector elements keep the closed result profile.
        (
            "fn helper()->Vec<i64> {vec_with_capacity<i64>(1usize)}",
            "let mut i=0; while i<2 {let made=helper(); i=i+1; 0} 42",
            "SPX-T252",
        ),
        // A consumed vector parameter is not a loop call.
        (
            "fn helper(items:own Vec<string>)->i64 {1}",
            "let mut i=0; while i<2 {let made=make(1); i=i+helper(made); 0} 42",
            "SPX-T252",
        ),
        // Replacing an outer vector is not admitted.
        (
            "fn helper()->i64 {1}",
            "let mut made=make(1); let mut i=0; while i<2 {made=make(2); i=i+1; 0} 42",
            "SPX-U105",
        ),
    ] {
        let text = format!("{}\n@id(\"calls.helper\") {helper}\n", source(body));
        let found = semaprax::check(&text, "refused.spx").unwrap_err();
        assert!(found.iter().any(|d| d.code == code), "{found:?}");
    }
}
