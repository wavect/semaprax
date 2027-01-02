//! Run with the Cargo test profile library as described in README.md.
use semaprax::structured_tasks::ranges::{ByteTransform, Cancellation, Config, Region};
use semaprax::{hir, parse};
use std::time::Instant;

fn main() {
    const N: usize = 4096;
    let source = include_str!("callbacks.spx");
    let program = hir::resolve(&parse(source, "callbacks.spx").unwrap()).unwrap();
    let plan = ByteTransform::prepare(
        &program,
        &[
            Region {
                bytes: 0..N / 2,
                callback: "transform.upper",
            },
            Region {
                bytes: N / 2..N,
                callback: "transform.stamp",
            },
        ],
    )
    .unwrap();
    let input: Vec<u8> = (0..N).map(|i| (i * 17 + 97) as u8).collect();
    let expected: Vec<u8> = input
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if i >= N / 2 {
                b.wrapping_add(i as u8)
            } else if i % 2 == 0 {
                b.to_ascii_uppercase()
            } else {
                b
            }
        })
        .collect();
    let cancel = Cancellation::new();
    println!("sample,workers,elapsed_ns");
    for sample in 0..=5 {
        for workers in if sample % 2 == 0 { [1, 2] } else { [2, 1] } {
            let buffer = input.clone();
            let original = (buffer.as_ptr(), buffer.capacity());
            let config = Config {
                workers,
                max_steps: 1_000,
            };
            let start = Instant::now();
            let output = plan.apply(config, buffer, &cancel).unwrap();
            let ns = start.elapsed().as_nanos();
            assert_eq!(output, expected);
            assert_eq!((output.as_ptr(), output.capacity()), original);
            if sample > 0 {
                println!("{sample},{workers},{ns}");
            }
        }
    }
}
