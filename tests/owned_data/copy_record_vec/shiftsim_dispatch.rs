//! Identical dispatch inputs and expected indices across the two record profiles.
//! Each arm uses the original declarations, including their stable identities.
use semaprax::{format, graph, interpreter, wasm};

const MODEL: &str = include_str!("../../../examples/shiftsim-typed-record-successor/src/model.spx");
const CURRENT: &str =
    include_str!("../../../examples/shiftsim-typed-record-successor/src/schedule.spx");
const PRIOR: &str = include_str!(
    "../../../docs/evidence/application-traversal-plan-adoption/schedule_before_traversal.txt"
);

fn declaration<'a>(input: &'a str, signature: &str) -> &'a str {
    let start = input.find(signature).unwrap();
    let id = input[..start].rfind("@id(").unwrap();
    let end = start + input[start..].find("\n}\n").unwrap() + 3;
    &input[id..end]
}

fn source(owned: bool, over: bool) -> String {
    let (row, scan) = if owned {
        ("Worker", "next_worker")
    } else {
        ("WorkerState", "next_server")
    };
    let mut text = String::from("module app.dispatch;\n");
    text.push_str(declaration(MODEL, &format!("record {row} {{")));
    if owned {
        for signature in [
            "fn worker_available(",
            "fn next_worker(",
            "fn next_worker_indexed_control(",
        ] {
            text.push_str(declaration(CURRENT, signature));
        }
    } else {
        text.push_str(declaration(PRIOR, "fn next_server("));
    }
    text.push_str(&format!(
        r#"
@id("app.main")
fn main() -> i64 {{
    let mut rows = vec_with_capacity<{row}>(3usize);
    let empty = {scan}(rows, 0usize, 3);
"#
    ));
    for (name, time) in [("A", 6), ("é", 3), ("δ", 3)] {
        let id = if owned {
            format!("id: \"{name}\", ")
        } else {
            String::new()
        };
        text.push_str(&format!(
            "    rows = vec_push<{row}>(rows, {row} {{ {id}free_at: {time} }});\n"
        ));
    }
    if over {
        // All three are busy. The original loop and the current fallback
        // must both reach the first invalid index before finding a worker.
        text.push_str(&format!(
            "    if {scan}(rows, 4usize, 2) == empty {{ 1 }} else {{ 2 }}\n}}\n"
        ));
        return text;
    }
    text.push_str(&format!(
        r#"
    let busy = {scan}(rows, 3usize, 2);
    let prefix = {scan}(rows, 0usize, 3);
    let partial = {scan}(rows, 2usize, 3);
    let first = {scan}(rows, 3usize, 3);
"#
    ));
    if owned {
        text.push_str(
            r#"
    let chosen = vec_field<Worker>(rows, first, "id") == str"é";
    rows = vec_update_field<Worker>(rows, first, 9, "free_at");
    let preserved = vec_field<Worker>(rows, first, "id") == str"é";
"#,
        );
    } else {
        text.push_str(
            "    rows = vec_set<WorkerState>(rows, first, WorkerState { free_at: 9 });\n",
        );
    }
    text.push_str(&format!("    let second = {scan}(rows, 3usize, 3);\n"));
    let ids = if owned {
        r#" && chosen && preserved && vec_field<Worker>(rows, second, "id") == str"δ" && vec_field<Worker>(rows, first, "free_at") == 9"#
    } else {
        ""
    };
    text.push_str(&format!("    if empty == 0usize && busy == 3usize && prefix == 0usize && partial == 1usize && first == 1usize && second == 2usize{ids} {{ 42 }} else {{ 1 }}\n}}\n"));
    text
}

fn compare(over: bool) {
    let (code, value) = if over { (2, 0) } else { (0, 42) };
    for owned in [false, true] {
        let source = source(owned, over);
        let ast = semaprax::check(&source, "dispatch.spx").unwrap();
        let canonical = format::canonical(&ast);
        let again = semaprax::check(&canonical, "dispatch.spx").unwrap();
        assert_eq!(format::canonical(&again), canonical);
        let wire = graph::to_json(&ast).unwrap();
        assert_eq!(wire, graph::to_json(&again).unwrap());
        for id in if owned {
            &[
                "shiftsim.worker.free_at",
                "shiftsim.schedule.worker_available",
                "shiftsim.schedule.next_worker.indexed_control",
            ][..]
        } else {
            &[
                "shiftsim.worker_state.free_at",
                "shiftsim.schedule.next_server",
            ][..]
        } {
            assert!(wire.contains(*id));
        }
        if !owned {
            super::runtime::run("archived-dispatch", &source, code, value, false);
            continue;
        }
        let root = crate::temp_dir::TempDir::new("owned-dispatch");
        let path = root.join("dispatch.spx");
        std::fs::write(&path, &source).unwrap();
        let result = interpreter::interpret(&path, "app.main", &[], &Default::default()).unwrap();
        interpreter::verify_envelope(&result.envelope).unwrap();
        let payload: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &payload["payload"]["outcome"];
        assert_eq!(result.returned, !over);
        if over {
            assert_eq!(outcome["status"]["domain_id"], "semaprax.vec.v1");
            assert_eq!(outcome["status"]["code"], code);
        } else {
            assert_eq!(outcome["value"], value.to_string());
        }
        crate::scoped_vec_field_native::run(&source, code, value);
        let bytes = wasm::emit_module(&ast).unwrap();
        wasmparser::Validator::new().validate_all(&bytes).unwrap();
        if over {
            // The private Wasm host uses 12 + vec code. Its vec-view mode
            // also requires a single successful read, whereas this scan has three.
            crate::owned_leaf_vec::run_host(&bytes, 12 + code, value, "none", None);
        } else {
            crate::owned_leaf_vec::run_host(&bytes, code, value, "field-update-one", None);
        }
    }
}

#[test]
fn shiftsim_dispatch_ties_prefixes_and_renewed_worker_ids() {
    compare(false);
}

#[test]
fn shiftsim_dispatch_excess_count_refuses_on_both_scans() {
    compare(true);
}
