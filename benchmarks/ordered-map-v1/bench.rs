//! Time an ordered map and its serial fold on the retained interpreter.
//!
//! Usage: `bench <workers> <length>`. Workers 1, 2 and 4 include the caller
//! and use `Collection` with one item per chunk. Workers 0 is the sequential
//! reference: direct retained calls to the same checked functions.
//!
//! Each of the five output lines holds two integers, the map and fold times in
//! nanoseconds. Preparation, input copies and checks are outside both timers.
//! Only the selected route is prepared, so peak RSS covers that route alone.

use semaprax::hir::ResolvedProgram;
use semaprax::interpreter::retained_call::{
    evaluate_retained_call, prepare_retained_call, PreparedRetainedCall, RetainedCallOutcome,
    RetainedValue,
};
use semaprax::structured_tasks::collection::{Cancellation, Collection, Config};
use std::hint::black_box;
use std::time::Instant;

const MAP: &str = "bench.scan";
const FOLD: &str = "bench.sum";
const SAMPLES: usize = 5;
const PAYLOAD_BYTES: usize = 128;
const MAX_ITEMS: usize = 256;
const MAX_STEPS: usize = 1_000_000;

fn payload(item: usize) -> Vec<u8> {
    (0..PAYLOAD_BYTES)
        .map(|at| ((item * 31 + at * 17 + (item * at) % 13) % 256) as u8)
        .collect()
}

/// The expected scan, computed without the compiler or interpreter.
fn oracle(bytes: &[u8]) -> i64 {
    bytes.iter().enumerate().fold(0, |total, (at, &byte)| {
        (total * 31 + i64::from(byte) * (at as i64 % 7 + 1)) % 1_000_003
    })
}

fn call(
    program: &ResolvedProgram,
    prepared: &PreparedRetainedCall,
    arguments: &[RetainedValue],
) -> i64 {
    let evaluation = evaluate_retained_call(program, prepared, arguments, MAX_STEPS)
        .expect("retained call runs");
    match evaluation.outcome {
        RetainedCallOutcome::Returned(RetainedValue::I64(value)) => value,
        other => panic!("unexpected outcome: {other:?}"),
    }
}

fn measure(
    inputs: &[Vec<u8>],
    map: impl Fn(Vec<Vec<u8>>) -> Vec<i64>,
    fold: impl Fn(Vec<i64>) -> i64,
) {
    let expected: Vec<i64> = inputs.iter().map(|bytes| oracle(bytes)).collect();
    let expected_sum: i64 = expected.iter().sum();
    for _ in 0..SAMPLES {
        let batch = black_box(inputs.to_vec());
        let started = Instant::now();
        let mapped = black_box(map(batch));
        let map_nanos = started.elapsed().as_nanos();
        assert_eq!(mapped, expected, "map values and input order");

        let started = Instant::now();
        let sum = black_box(fold(mapped));
        let fold_nanos = started.elapsed().as_nanos();
        assert_eq!(sum, expected_sum, "fold value");

        println!("{map_nanos} {fold_nanos}");
    }
}

fn main() {
    let arguments: Vec<usize> = std::env::args()
        .skip(1)
        .map(|argument| argument.parse().expect("arguments are integers"))
        .collect();
    let [workers, length] = arguments[..] else {
        panic!("usage: bench <workers: 0|1|2|4> <length: 0..=256>");
    };
    assert!(matches!(workers, 0 | 1 | 2 | 4), "workers: 0, 1, 2 or 4");
    assert!(length <= MAX_ITEMS, "length: 0..=256");

    let source = include_str!("input.spx");
    let ast = semaprax::parse(source, "input.spx").expect("source parses");
    let program = semaprax::hir::resolve(&ast).expect("source resolves");
    let inputs: Vec<Vec<u8>> = (0..length).map(payload).collect();

    if workers == 0 {
        let scan = prepare_retained_call(&program, MAP).expect("map is admitted");
        let sum = prepare_retained_call(&program, FOLD).expect("fold is admitted");
        measure(
            &inputs,
            |batch| {
                batch
                    .into_iter()
                    .map(|bytes| call(&program, &scan, &[RetainedValue::Bytes(bytes)]))
                    .collect()
            },
            |values| {
                values.into_iter().fold(0, |total, item| {
                    let pair = [RetainedValue::I64(total), RetainedValue::I64(item)];
                    call(&program, &sum, &pair)
                })
            },
        );
    } else {
        let collection = Collection::prepare(&program, MAP, FOLD).expect("callbacks are admitted");
        let cancel = Cancellation::new();
        measure(
            &inputs,
            |batch| {
                let config = Config {
                    workers,
                    chunk: 1,
                    max_steps: MAX_STEPS,
                };
                collection.map(config, batch, &cancel).expect("map runs")
            },
            |values| {
                collection
                    .fold(0, values, MAX_STEPS, &cancel)
                    .expect("fold runs")
            },
        );
    }
}
