//! Opt-in, parse-only, non-authoritative editor advisory. No files are read.
use semaprax::ast::{expression_statement, ExprKind};
use serde_json::json;
use std::io::{self, Read};

fn main() {
    let mut bytes = Vec::new();
    if io::stdin()
        .take((256 * 1024 + 1) as u64)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > 256 * 1024
    {
        std::process::exit(2);
    }
    let Ok(source) = String::from_utf8(bytes) else {
        std::process::exit(2)
    };
    let mut spans = Vec::new();
    let status = match semaprax::parse(&source, "editor.spx") {
        Err(_) => "parse_error",
        Ok(program) => {
            for function in &program.functions {
                function.body.visit_all_nodes(&mut |expr| {
                    if let ExprKind::Block { statements, .. } = &expr.kind {
                        for statement in statements {
                            if let Some(value) = expression_statement::value(statement) {
                                if matches!(&value.kind, ExprKind::Int(_) | ExprKind::Bool(_)) {
                                    let spelling = &source[value.span.start..value.span.end];
                                    if spelling == "true"
                                        || spelling == "false"
                                        || (!spelling.is_empty()
                                            && spelling.bytes().all(|b| b.is_ascii_digit()))
                                    {
                                        spans.push((value.span.start, value.span.end));
                                    }
                                }
                            }
                        }
                    }
                });
            }
            "parsed"
        }
    };
    spans.sort_unstable();
    spans.dedup();
    let status = if spans.len() > 256 {
        spans.clear();
        "limit"
    } else {
        status
    };
    println!(
        "{}",
        json!({"schema":"semaprax.editor-parse-advisory.v1", "source":source,
                            "status":status, "spans":spans})
    );
}
