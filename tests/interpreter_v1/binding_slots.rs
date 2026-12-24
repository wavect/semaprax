//! Large, nested and recursive call frames find every binding. The results and
//! step counts are those of the compiler that hashed each identity.
use super::{cli, write_temp};

/// Sixty live bindings in one frame, read and assigned from nested blocks that
/// reuse the same positions, in a function that also calls itself.
fn source() -> String {
    let mut source = String::from(
        "module frames;\n@id(\"frames.walk\")\nfn walk(depth: i64) -> i64\n{\n    let mut total = depth;\n",
    );
    for index in 0..60 {
        source.push_str(&format!("    let v{index} = depth * {index} + 1;\n"));
    }
    source.push_str(
        "    let mut turn = 0;\n    while turn < 3 {\n        let left = turn + v0;\n        if turn == 1 {\n            let a = left + v59;\n            let b = a - v31;\n            total = total + b;\n        } else {\n            let c = left * 2;\n            total = total + c + v17;\n        }\n        turn = turn + 1;\n    }\n",
    );
    source.push_str("    if depth > 0 { total = total + walk(depth - 1); }\n    total");
    for index in 0..60 {
        source.push_str(&format!(" + v{index}"));
    }
    source.push_str("\n}\n@id(\"frames.main\")\nfn main() -> i64 { walk(20) }\n");
    source
}

#[test]
fn binding_slots_keep_results_and_steps_of_large_frames() {
    let path = write_temp(&source());
    let file = path.to_str().unwrap();
    let run = |budget: &str| {
        let output = cli(&["run", file, "--json", "--max-steps", budget]);
        let envelope: serde_json::Value = serde_json::from_str(&output.1).unwrap();
        (
            envelope["payload"]["fuel"]["steps_used"].clone(),
            envelope["payload"]["outcome"].clone(),
        )
    };
    let returned = serde_json::json!({"kind": "returned", "type": "i64", "value": "386442"});
    assert_eq!(run("10896"), (10_896.into(), returned));
    let exhausted = serde_json::json!({"kind": "fuel_exhausted"});
    assert_eq!(run("10895"), (10_895.into(), exhausted));
    std::fs::remove_file(path).unwrap();
}
