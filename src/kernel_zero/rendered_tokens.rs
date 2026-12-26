//! What the formatter kernel is verified to render, checked in with its digest.
//!
//! `rendered_tokens.tsv` records the SHA-256 of the five renderer sources and,
//! per lane, inputs with the bytes each must yield (`bool` and the operators
//! exhaustively, integers and scalars at their boundaries). This test replays
//! the kernel for every row. A process that only formats does not replay it:
//! it writes the Rust spelling, which is what a candidate had to equal anyway.

use sha2::{Digest, Sha256};

use super::{
    canonical_bool_renderer, canonical_char_renderer, canonical_int_renderer,
    canonical_operator_renderer, canonical_string_renderer,
};
use crate::ast::{BinaryOp, UnaryOp};

const TABLE: &str = include_str!("rendered_tokens.tsv");
const TABLE_SHA256: &str = "00b96fdb6eaf88637643eab9310ae09e47b6bf01b60554b978c39f75aa88a0ba";

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn the_kernel_renders_the_checked_in_table() {
    assert_eq!(sha256(TABLE.as_bytes()), TABLE_SHA256, "the table changed");
    let binary = [
        BinaryOp::Add,
        BinaryOp::Sub,
        BinaryOp::Mul,
        BinaryOp::Div,
        BinaryOp::Rem,
        BinaryOp::Eq,
        BinaryOp::Ne,
        BinaryOp::Lt,
        BinaryOp::Le,
        BinaryOp::Gt,
        BinaryOp::Ge,
        BinaryOp::And,
        BinaryOp::Or,
    ];
    let mut rows = [0usize; 7];
    for row in TABLE.lines() {
        let mut fields = row.split('\t');
        let (Some(lane), Some(input), Some(expected), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            panic!("malformed row {row:?}");
        };
        if lane == "source" {
            let source = match input {
                "canonical_bool_renderer.spx" => canonical_bool_renderer::SOURCE,
                "canonical_char_renderer.spx" => canonical_char_renderer::SOURCE,
                "canonical_int_renderer.spx" => canonical_int_renderer::SOURCE,
                "canonical_operator_renderer.spx" => canonical_operator_renderer::SOURCE,
                "canonical_string_renderer.spx" => canonical_string_renderer::SOURCE,
                other => panic!("unknown renderer source {other}"),
            };
            assert_eq!(sha256(source.as_bytes()), expected, "{input}");
            rows[0] += 1;
            continue;
        }
        let scalar = || input.parse::<u32>().expect("scalar");
        let (kind, rendered) = match lane {
            "bool" => (1, canonical_bool_renderer::render(input == "true")),
            "binary" => (
                2,
                canonical_operator_renderer::render_binary(
                    *binary
                        .iter()
                        .find(|op| op.text() == input)
                        .expect("binary operator"),
                ),
            ),
            "unary" => (
                3,
                canonical_operator_renderer::render_unary(if input == "-" {
                    UnaryOp::Neg
                } else {
                    UnaryOp::Not
                }),
            ),
            "int" => (
                4,
                canonical_int_renderer::render(input.parse().expect("integer")),
            ),
            "char" => (5, canonical_char_renderer::render(scalar())),
            "string" => (6, canonical_string_renderer::render(scalar())),
            other => panic!("unknown lane {other}"),
        };
        let rendered: String = rendered
            .unwrap_or_else(|refusal| panic!("{row:?}: {refusal:?}"))
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(rendered, expected, "{lane} {input}");
        rows[kind] += 1;
    }
    assert_eq!(rows, [5, 2, 13, 2, 11, 20, 20]);
}
