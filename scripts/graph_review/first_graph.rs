//! Local timing probe. Includes every check in the ordinary graph path.
//! Each process reports one cold graph followed by five repetitions.
#![forbid(unsafe_code)]
use semaprax::{digest_hex::LowerHex, graph, parse, verify};
use sha2::{Digest, Sha256};
use std::time::Instant;

const SOURCE: &str = include_str!("../../benchmarks/cross-language-v1/vera/recursion/good.spx");

fn main() {
    let mut samples = Vec::new();
    let mut first = None;
    for _ in 0..6 {
        let start = Instant::now();
        let program = parse(SOURCE, "snapshot.spx").expect("probe parse");
        let parsed = Instant::now();
        assert!(!verify::verify(&program)
            .iter()
            .any(|d| d.severity.is_error()));
        let checked = Instant::now();
        let mut data = graph::to_json(&program).expect("probe graph");
        let done = Instant::now();
        data.push('\n');
        if let Some(expected) = &first {
            assert_eq!(expected, &data);
        } else {
            first = Some(data);
        }
        samples.push(serde_json::json!({
            "parse_ns": (parsed-start).as_nanos(),
            "verify_ns": (checked-parsed).as_nanos(),
            "graph_ns": (done-checked).as_nanos(),
        }));
    }
    let data = first.expect("graph");
    println!(
        "{}",
        serde_json::json!({
            "schema":"semaprax.first-graph.v1",
            "source":format!("sha256:{:x}",LowerHex(Sha256::digest(SOURCE.as_bytes()))),
            "graph":format!("sha256:{:x}",LowerHex(Sha256::digest(data.as_bytes()))),
            "samples":samples,
        })
    );
}
