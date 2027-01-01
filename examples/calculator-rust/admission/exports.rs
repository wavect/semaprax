//! Replacement consumer main for the generated host-free calculator package.
mod measure;

use core::num::NonZeroU32;
use std::hint::black_box;
use std::time::{Duration, Instant};

use semaprax_generated_native_rust_sdk::{
    exports, Functions, NativeRustSdk, NativeRustSdkAdmissionError, NativeRustSdkCallError,
    NativeRustSdkStatusClass,
};

fn controls() {
    assert!(matches!(
        NativeRustSdk::new(Functions {}, &["unexpected.capability"]),
        Err(NativeRustSdkAdmissionError)
    ));
    let contract = || NativeRustSdkCallError::Semantic {
        domain_id: "semaprax.native-rust-semantics.v1",
        code: NonZeroU32::MIN,
        class: NativeRustSdkStatusClass::Contract,
        retryable: false,
    };
    assert_eq!(exports::divide(1, 0), Err(exports::Error::Call(contract())));
    assert_eq!(exports::divide(84, 2), Ok(42));
    let mut sdk = NativeRustSdk::new(Functions {}, &[]).unwrap();
    assert_eq!(sdk.divide(1, 0), Err(contract()));
    assert_eq!(sdk.divide(84, 2), Ok(42));
}

fn additions(calls: i64, mut add: impl FnMut(i64, i64) -> i64) -> (i64, bool) {
    let mut checksum = 0;
    let mut correct = true;
    for value in 1..=calls {
        let result = black_box(add(black_box(value), black_box(2)));
        correct &= result == value + 2;
        checksum += result;
    }
    (checksum, correct)
}

fn main() {
    controls();
    measure::paired("exports", |reuse: bool, calls: i64| -> (Duration, i64) {
        let start = Instant::now();
        let (checksum, correct) = if reuse {
            let mut sdk = NativeRustSdk::new(Functions {}, &[]).unwrap();
            additions(calls, |a, b| sdk.add(a, b).unwrap())
        } else {
            additions(calls, |a, b| exports::add(a, b).unwrap())
        };
        let elapsed = start.elapsed();
        assert!(correct);
        assert_eq!(checksum, calls * (calls + 1) / 2 + 2 * calls);
        (elapsed, checksum)
    });
}
