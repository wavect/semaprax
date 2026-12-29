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

fn main() {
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
