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
@id("calls.row") fn row(value:i64)->Vec<i64> requires value<4 {
 let mut out=vec_with_capacity<i64>(2usize);
 out=vec_push<i64>(out,value);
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
@id("calls.joined") fn joined(parts:own Vec<string>,separator:borrow str)->string {
 let mut out="";
 for part in parts {
  if str_len_bytes(part)==0 {continue;}
  out=string_concat(out,string_from_str(part));
  out=string_concat(out,string_from_str(separator));
 }
 out
}
@id("calls.both") fn both(left:own Vec<string>,right:own Vec<string>)->i64 {
 let total=size(left)+size(right);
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
    // `semaprax run` retries helpers that return `string` on this profile.
    let options = Default::default();
    let result = interpreter::interpret(&path, "app.main", &[], &options)
        .or_else(|_| interpreter::internal_strings::interpret(&path, "app.main", &[], &options))
        .unwrap();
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

/// Nested vectors build their rows in loops, so a helper may return `Vec<i64>`.
#[test]
fn scalar_vector_results_settle_every_iteration_on_every_engine() {
    run(
        " let mut total=0;\n let mut i=0;\n while i<4 {\n  let kept=row(1);\n  let next=row(i);\n  total=total+vec_get<i64>(kept,0usize)+vec_get<i64>(next,0usize);\n  i=i+1;\n  if total==100 {break;}\n  0\n }\n total+32",
        None,
    );
    run(
        " let mut i=0;\n while i<9 {\n  let kept=row(1);\n  let next=row(i);\n  i=i+1;\n  0\n }\n 42",
        Some(("semaprax.contract.v1", 1, "9")),
    );
}

#[test]
fn neighbouring_vector_loop_calls_stay_refused() {
    for (helper, body, code) in [
        // Consuming a scalar vector that lives across iterations.
        (
            "fn helper(items:own Vec<i64>)->i64 {1}",
            "let made=vec_with_capacity<i64>(1usize); let mut i=0; while i<2 {i=i+helper(made); 0} 42",
            "SPX-T252",
        ),
        // Consuming a vector that lives across iterations.
        (
            "fn helper(items:own Vec<string>)->i64 {1}",
            "let made=make(1); let mut i=0; while i<2 {i=i+helper(made); 0} 42",
            "SPX-T252",
        ),
        // An update of another vector does not replace this one.
        (
            "fn helper()->i64 {1}",
            "let mut made=make(1); let mut i=0; while i<2 {let next=make(2); made=vec_clear<string>(next); i=i+1; 0} 42",
            "SPX-U105",
        ),
    ] {
        let text = format!("{}\n@id(\"calls.helper\") {helper}\n", source(body));
        let found = semaprax::check(&text, "refused.spx").unwrap_err();
        assert!(found.iter().any(|d| d.code == code), "{found:?}");
    }
}

#[test]
fn text_elements_are_direct_call_operands_in_loops_on_every_engine() {
    run(
        r#" let items=make(3);
 let mut total=0;
 let mut i=0usize;
 while i<vec_len<string>(items) {
  total=total+str_len_bytes(vec_str_at(items,i));
  let copy=string_from_str(vec_str_at(items,i));
  if str_starts_with(vec_str_at(items,i),str"it") {total=total+string_len(copy);}
  i=i+1usize;
  0
 }
 if total==24 {42}else{0}"#,
        None,
    );
    run(
        " let mut total=0;\n while total<9 {\n  let kept=make(2);\n  total=total+str_len_bytes(vec_str_at(kept,2usize));\n  0\n }\n 42",
        Some(("semaprax.vec.v1", 2, "14")),
    );
}

#[test]
fn string_vectors_move_into_calls_in_loops_on_every_engine() {
    // A named vector, a direct result and two vectors in one call.
    run(
        r#" let mut total=0;
 let mut round=0;
 while round<20 {
  let parts=words(str"ab cde f");
  let line=joined(parts,str"-");
  total=total+string_len(line)+both(make(1),make(2));
  round=round+1;
  0
 }
 if total==420 {42}else{0}"#,
        None,
    );
    // The second argument fails after the first vector is staged.
    run(
        " let mut round=1;\n while round<9 {\n  let made=make(2);\n  let got=both(made,make(round));\n  round=round+1;\n  0\n }\n 42",
        Some(("semaprax.contract.v1", 1, "9")),
    );
}

const TRAVERSE: &str = r#" let names=words(str"ab cde f");
 let mut total=0;
 for name in names {
  if name==str"cde" {continue;}
  let more: Vec<string> = make(2);
  for other in more {
   total+=str_len_bytes(name)*str_len_bytes(other);
   if total>20 {break;}
  }
 }
 let none=make(0);
 for name in none { total+=str_len_bytes(name)+1000; }
 if total==24 && size(names)==6 {42}else{0}"#;

#[test]
fn for_visits_the_elements_of_a_string_vector_on_every_engine() {
    run(TRAVERSE, None);
}

#[test]
fn string_vector_traversal_round_trips_and_is_the_indexed_loop() {
    let ast = semaprax::check(&source(TRAVERSE), "traverse.spx").unwrap();
    let canonical = format::canonical(&ast);
    for head in [
        "for name in names {",
        "for other in more {",
        "for part in parts {",
    ] {
        assert!(canonical.contains(head), "{canonical}");
    }
    let again = semaprax::check(&canonical, "traverse.spx").unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(
        graph::to_json(&ast).unwrap(),
        graph::to_json(&again).unwrap()
    );
    let calls = graph::to_json(&ast).unwrap();
    assert!(calls.contains("\"callee\":\"core.vec.str-at\""));
    // A comment inside the body keeps its place.
    let noted = canonical.replace(
        "for name in names {",
        "for name in names {\n        // each word",
    );
    let program = semaprax::parse(&noted, std::path::Path::new("traverse.spx")).unwrap();
    let (_, comments) = semaprax::lexer::lex_with_comments(&noted, "traverse.spx").unwrap();
    let printed = format::comments::canonical_with_comments(&program, &comments);
    assert!(printed.contains("// each word"), "{printed}");
}

/// Two loops over one vector only read it; the inner length is no transfer
/// (#2955).
const NESTED: &str = r#" let names=words(str"ab cde f");
 let mut total=0;
 for left in names {
  for right in names { if left==right {total+=1;} total+=str_len_bytes(left)*str_len_bytes(right); }
 }
 let first=vec_str_at(names,0usize);
 let count=vec_len<string>(names);
 if total==39 && count==3usize && str_len_bytes(first)==2 {42}else{0}"#;

#[test]
fn nested_loops_read_one_string_vector_on_every_engine() {
    run(NESTED, None);
    let ast = semaprax::check(&source(NESTED), "nested.spx").unwrap();
    let canonical = format::canonical(&ast);
    let again = semaprax::check(&canonical, "nested.spx").unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(
        graph::to_json(&ast).unwrap(),
        graph::to_json(&again).unwrap()
    );
    // Changing or moving the vector under a live element view stays refused.
    for body in [
        " let mut names=words(str\"ab c\"); let mut total=0;\n for left in names { names=vec_push<string>(names,\"x\"); total+=str_len_bytes(left); }\n total",
        " let names=words(str\"ab c\"); let left=vec_str_at(names,0usize);\n let moved=both(names,make(1));\n str_len_bytes(left)+moved",
    ] {
        let source = source(body);
        let refused = match semaprax::check(&source, "nested.spx") {
            Err(_) => true,
            Ok(ast) => semaprax::hir::resolve(&ast).is_err(),
        };
        assert!(refused, "{source}");
    }
}
