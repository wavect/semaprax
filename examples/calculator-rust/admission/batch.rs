// Compare a hand-maintained bound with the generated adapter for math.spx.
// Both routes use the same SDK error type and the same borrowed input slice.
#![forbid(unsafe_code)]
use semaprax_generated_native_rust_sdk::{
    batch::{self, BatchError},
    named, remaining_crossings, Callbacks, NativeRustSdk, NativeRustSdkCallError,
    NativeRustSdkImportResult, NativeRustSdkImports,
};
use std::cell::Cell;

type Outcome = Result<Vec<i64>, BatchError<i64>>;

fn manual<H: NativeRustSdkImports>(sdk: &mut NativeRustSdk<H>, calls: &[named::apply]) -> Outcome {
    let maximum = remaining_crossings(sdk) / 3;
    if calls.len() > maximum as usize {
        return Err(BatchError::Insufficient {
            requested: calls.len(),
            maximum,
        });
    }
    let mut completed = Vec::with_capacity(calls.len());
    for call in calls {
        match sdk.apply(call.value) {
            Ok(value) => completed.push(value),
            Err(error) => return Err(BatchError::Call { completed, error }),
        }
    }
    Ok(completed)
}

fn generated<H: NativeRustSdkImports>(
    sdk: &mut NativeRustSdk<H>,
    calls: &[named::apply],
) -> Outcome {
    batch::apply(sdk, calls)
}

fn exercise(manual_loop: bool) -> (Outcome, u32, usize) {
    let count = Cell::new(0);
    let callbacks = Callbacks {
        double: |value: i64| {
            count.set(count.get() + 1);
            if value == 0 {
                NativeRustSdkImportResult::HostFailure
            } else {
                NativeRustSdkImportResult::Success(value * 2)
            }
        },
        adjust: |value: i64| {
            count.set(count.get() + 1);
            NativeRustSdkImportResult::Success(value + 2)
        },
    };
    let mut sdk = NativeRustSdk::new(callbacks, &["host.math"]).unwrap();
    let run = if manual_loop { manual } else { generated };
    let input = |value| named::apply { value };
    let oversized: Vec<_> = (1..=1366).map(input).collect();
    assert_eq!(
        run(&mut sdk, &oversized),
        Err(BatchError::Insufficient {
            requested: 1366,
            maximum: 1365
        })
    );
    assert_eq!(count.get(), 0);
    assert_eq!(remaining_crossings(&sdk), 4096);
    assert_eq!(run(&mut sdk, &[input(2), input(20)]), Ok(vec![6, 42]));
    let result = run(&mut sdk, &[input(7), input(0), input(9)]);
    (result, remaining_crossings(&sdk), count.get())
}

// Ten pairs of 64 calls fit the same SDK's 4,096-crossing budget.
fn compare_storage() {
    use semaprax_generated_native_rust_sdk::batch_into;
    let host = Callbacks {
        double: |value: i64| NativeRustSdkImportResult::Success(value * 2),
        adjust: |value: i64| NativeRustSdkImportResult::Success(value + 2),
    };
    let mut sdk = NativeRustSdk::new(host, &["host.math"]).unwrap();
    let mut slots = [0_i64; 64];
    let mut result_bytes = 0;
    for start in 0..10 {
        let calls: [_; 64] = std::array::from_fn(|i| named::apply {
            value: start * 64 + i as i64,
        });
        let values = batch::apply(&mut sdk, &calls).unwrap();
        result_bytes += std::mem::size_of_val(values.as_slice());
        batch_into::apply(&mut sdk, &calls, &mut slots).unwrap();
        assert_eq!(values, slots);
        assert!(slots
            .iter()
            .zip(&calls)
            .all(|(&result, input)| result == input.value * 2 + 2));
    }
    assert_eq!(remaining_crossings(&sdk), 256);
    assert_eq!(result_bytes, 5120);
    assert_eq!(std::mem::size_of_val(&slots), 512);
}

fn main() {
    compare_storage();
    let expected = (
        Err(BatchError::Call {
            completed: vec![16],
            error: NativeRustSdkCallError::HostFailed,
        }),
        4085,
        7,
    );
    assert_eq!(exercise(true), expected);
    assert_eq!(exercise(false), expected);
}
