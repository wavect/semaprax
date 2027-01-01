#![forbid(unsafe_code)]
use core::num::NonZeroU32;
use math_bridge::semaprax;
use std::sync::Mutex;

semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure status "host.math.v1" bind {
            |x| x.checked_mul(2).ok_or(ImportError {
                code: ::core::num::NonZeroU32::new(17).unwrap(),
                retryable: false,
            })
        };
    import rust fn notify(value: i64) -> ()
        effects { host.math }
        failure infallible bind { |x| crate::record(x) };
    fn apply(value: i64) -> i64 uses { host.math } {
        let result_value = twice(value);
        notify(result_value);
        result_value + 2
    }
}

static EVENTS: Mutex<Vec<i64>> = Mutex::new(Vec::new());

fn record(value: i64) {
    EVENTS.lock().unwrap().push(value);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert!(matches!(
        math::connect(&[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert!(EVENTS.lock().unwrap().is_empty());

    let mut sdk = math::connect(&["host.math"])?;
    assert_eq!(
        sdk.apply(i64::MAX),
        Err(math::NativeRustSdkCallError::Semantic {
            domain_id: "host.math.v1",
            class: math::NativeRustSdkStatusClass::Import,
            code: NonZeroU32::new(17).unwrap(),
            retryable: false,
        })
    );
    assert!(EVENTS.lock().unwrap().is_empty());
    let answer = sdk.apply(20)?;
    assert_eq!(EVENTS.lock().unwrap().as_slice(), [40]);
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
