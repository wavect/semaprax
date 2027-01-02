//! `semaprax fmt` keeps a `//` comment in the branch of the `if` that holds it
//! (`docs/CANONICAL-COMMENTS-V1.md`, comments in branches).

use crate::temp_dir::TempDir;
use semaprax::format::{canonical, comments::canonical_with_comments};
use std::process::Command;

/// The canonical text, checked to be a fixed point that holds every comment
/// once, in order, and the same program as `source`.
fn formatted(source: &str) -> String {
    let (program, comments) = semaprax::parse_with_comments(source, "branches.spx").unwrap();
    let once = canonical_with_comments(&program, &comments);
    let (again, kept) = semaprax::parse_with_comments(&once, "branches.spx").unwrap();
    assert_eq!(canonical_with_comments(&again, &kept), once, "{once}");
    assert_eq!(canonical(&again), canonical(&program), "{once}");
    let texts = |comments: &semaprax::lexer::Comments| -> Vec<String> {
        let items = comments.items.iter();
        items.map(|comment| comment.text.clone()).collect()
    };
    assert_eq!(texts(&kept), texts(&comments), "{once}");
    once
}

/// A module with one function that has this body.
fn body(text: &str) -> String {
    format!(
        "module app.branches;\n\n@id(\"app.pick\")\nfn pick(ready: bool, level: i64) -> i64\n{{\n{text}}}\n"
    )
}

fn success(args: &[&str]) -> Vec<u8> {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn the_reported_binding_is_already_canonical() {
    let source = "module example;\n\n@id(\"example.choose\")\nfn choose(ready: bool) -> i64\n{\n    let x = if ready {\n        1\n    } else {\n        // fallback when offline\n        0\n    };\n    x\n}\n";
    assert_eq!(formatted(source), source);
}

#[test]
fn fmt_keeps_branch_comments_and_the_result() {
    let main =
        "\n@id(\"app.main\")\nfn main() -> i64\n{\n    pick(true, 3) * 10 + pick(false, 2)\n}\n";
    let source = body(
        "    let mut total = if ready { // online\n        1\n    } else {\n        // fallback when offline\n        0 // nothing\n    };\n    total = if level > 1 {\n        // deep\n        if level > 2 {\n            // deepest\n            total + 4\n        } else { total + 2 }\n    } else { total };\n    if \"// { stays }\" == \"// { stays }\" {\n        // equal texts\n        total\n    } else {\n        0\n\n        // never\n    }\n",
    ) + main;
    let expected = body(
        "    let mut total = if ready {\n        // online\n        1\n    } else {\n        // fallback when offline\n        0\n        // nothing\n    };\n    total = if level > 1 {\n        // deep\n        if level > 2 {\n            // deepest\n            total + 4\n        } else {\n            total + 2\n        }\n    } else {\n        total\n    };\n    if \"// { stays }\" == \"// { stays }\" {\n        // equal texts\n        total\n    } else {\n        0\n        // never\n    }\n",
    ) + main;
    assert_eq!(formatted(&source), expected);

    let root = TempDir::new("fmt-branch-comments");
    let path = root.join("branches.spx");
    std::fs::write(&path, &source).unwrap();
    let file = path.to_str().unwrap();
    success(&["check", file]);
    let graph = success(&["graph", file]);
    assert_eq!(success(&["run", file]), b"52\n");

    success(&["fmt", file]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    success(&["fmt", file, "--check"]);
    success(&["fmt", file]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);

    success(&["check", file]);
    assert_eq!(success(&["graph", file]), graph);
    assert_eq!(success(&["run", file]), b"52\n");
    root.close().unwrap();
}

#[test]
fn a_statement_chain_keeps_comments_in_and_between_its_branches() {
    let source = body(
        "    let mut x = 0;\n    if ready { // first\n        x = 1;\n    }\n    // otherwise\n    else if level > 0 {\n        x = 2; // second\n    } else {\n        // nothing to do\n    }\n    x\n",
    );
    let expected = body(
        "    let mut x = 0;\n    if ready {\n        // first\n        x = 1;\n    } else if level > 0 {\n        // otherwise\n        x = 2;\n        // second\n    } else {\n        // nothing to do\n    }\n    x\n",
    );
    assert_eq!(formatted(&source), expected);
}

#[test]
fn a_value_chain_nests_and_outer_comments_stay_outside() {
    let source = body(
        "    let x = if ready // why\n    { 1 } else if level > 0 { // second\n        2\n    } else { 3 } // done\n    ;\n    x\n",
    );
    let expected = body(
        "    // why\n    let x = if ready {\n        1\n    } else {\n        if level > 0 {\n            // second\n            2\n        } else {\n            3\n        }\n    };\n    // done\n    x\n",
    );
    assert_eq!(formatted(&source), expected);
}

#[test]
fn an_if_without_a_comment_inside_keeps_its_line() {
    let source = body(
        "    // above\n    let x = if ready { 1 } else { 0 };\n    // after\n    let y = if level > 0 {\n        // only this one opens\n        let z = if ready { x } else { 2 };\n        z\n    } else {\n        3\n    };\n    if ready { x } else { y }\n    // end\n",
    );
    assert_eq!(formatted(&source), source);

    // Inside a larger expression the comment leads the statement, as before.
    let operand = body("    1 + if ready {\n        // one\n        1\n    } else { 0 }\n");
    let expected = body("    // one\n    1 + if ready { 1 } else { 0 }\n");
    assert_eq!(formatted(&operand), expected);
}
