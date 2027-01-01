#![forbid(unsafe_code)]
use core::cell::Cell;
use core::num::NonZeroU32;
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure status "host.math.v1";
    fn apply(value: i64) -> i64 uses { host.math } { twice(value) + 2 }
}

fn twice(value: i64) -> Result<i64, math::ImportError> {
    if value <= 0 {
        return Err(math::ImportError {
            code: NonZeroU32::new(17).unwrap(),
            retryable: value < 0,
        });
    }
    Ok(value.checked_mul(2).expect("deliberate host overflow"))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let calls = Cell::new(0);
    let host = || math::Functions {
        twice: |value| {
            calls.set(calls.get() + 1);
            twice(value)
        },
    };

    // Declaring a capability selects it for the SDK. The caller still grants it.
    assert_eq!(math::SEMAPRAX_NATIVE_RUST_SDK_CAPABILITIES, &["host.math"]);
    assert!(matches!(
        math::NativeRustSdk::new(host(), &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    let mut sdk = math::NativeRustSdk::new(host(), &["host.math"])?;
    assert_eq!(calls.get(), 0);

    // A retryable status is advice for the caller. The bridge never retries.
    for (value, retryable, count) in [(-1, true, 1), (0, false, 2)] {
        assert_eq!(
            sdk.apply(value),
            Err(math::NativeRustSdkCallError::Semantic {
                domain_id: "host.math.v1",
                class: math::NativeRustSdkStatusClass::Import,
                code: NonZeroU32::new(17).unwrap(),
                retryable,
            })
        );
        assert_eq!(calls.get(), count);
    }

    // Suppress only the deliberate panic's output in this single-threaded example.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let panicked = sdk.apply(i64::MAX);
    std::panic::set_hook(hook);
    assert_eq!(panicked, Err(math::NativeRustSdkCallError::HostPanicked));
    assert_eq!(calls.get(), 3);

    // The host can double this value. The checked addition in SEMAPRAX fails.
    assert_eq!(
        sdk.apply(i64::MAX / 2),
        Err(math::NativeRustSdkCallError::Semantic {
            domain_id: "semaprax.native-rust-semantics.v1",
            class: math::NativeRustSdkStatusClass::Semantic,
            code: NonZeroU32::new(2).unwrap(),
            retryable: false,
        })
    );
    assert_eq!(calls.get(), 4);

    let result = sdk.apply(20)?;
    assert_eq!(calls.get(), 5);
    assert_eq!(result, 42);
    println!("{result}");
    Ok(())
}
