// A borrowing host cannot survive its receiver.
use semaprax_generated_native_rust_sdk::{Functions, ImportError, NativeRustSdk};

fn double(state: &mut i64, value: i64) -> i64 {
    *state = value;
    value
}
fn adjust(state: &mut i64, _: i64) -> Result<i64, ImportError> {
    Ok(*state)
}

fn main() {
    let host = {
        let mut state = 0;
        Functions { double, adjust }.with_state(&mut state)
    };
    let mut sdk = NativeRustSdk::new(host, &["host.math"]).unwrap();
    let _ = sdk.apply(20);
}
