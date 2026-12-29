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
    fn apply(value: i64) -> i64 uses { host.math } {
        let doubled = twice(value);
        let adjusted = doubled + 2;
        if doubled > 0 { adjusted } else { twice(1) }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let calls = Cell::new(0);
    let code = NonZeroU32::new(17).unwrap();
    let host = || math::Functions {
        twice: |value: i64| {
            calls.set(calls.get() + 1);
            value
                .checked_mul(2)
                .filter(|result| *result > 0)
                .ok_or(math::ImportError {
                    code,
                    retryable: false,
                })
        },
    };
    assert!(matches!(
        math::NativeRustSdk::new(host(), &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert_eq!(calls.get(), 0);

    let mut sdk = math::NativeRustSdk::new(host(), &["host.math"])?;
    // A failed initializer must stop before the fallback callback.
    assert_eq!(
        sdk.apply(0),
        Err(math::NativeRustSdkCallError::Semantic {
            domain_id: "host.math.v1",
            class: math::NativeRustSdkStatusClass::Import,
            code,
            retryable: false,
        })
    );
    assert_eq!(calls.get(), 1);
    let answer = sdk.apply(20)?;
    assert_eq!(calls.get(), 2);
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
