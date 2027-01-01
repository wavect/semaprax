#![forbid(unsafe_code)]
use core::num::NonZeroU32;
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure status "host.math.v1" bind crate::host::double;
    import rust fn notify(value: i64) -> ()
        effects { host.math }
        failure infallible bind crate::host::record;
    fn apply(value: i64) -> i64 uses { host.math } {
        let result_value = twice(value);
        notify(result_value);
        result_value + 2
    }
}

mod host {
    use super::{math, NonZeroU32};
    use std::sync::Mutex;

    static EVENTS: Mutex<Vec<(&'static str, i64)>> = Mutex::new(Vec::new());

    pub(crate) fn double(value: i64) -> Result<i64, math::ImportError> {
        EVENTS.lock().unwrap().push(("double", value));
        value.checked_mul(2).ok_or(math::ImportError {
            code: NonZeroU32::new(17).unwrap(),
            retryable: false,
        })
    }

    pub(crate) fn record(value: i64) {
        EVENTS.lock().unwrap().push(("record", value));
    }

    pub(crate) fn take_events() -> Vec<(&'static str, i64)> {
        std::mem::take(&mut *EVENTS.lock().unwrap())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert!(matches!(
        math::connect(&[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert!(host::take_events().is_empty());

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
    assert_eq!(host::take_events(), [("double", i64::MAX)]);
    let answer = sdk.apply(20)?;
    assert_eq!(host::take_events(), [("double", 20), ("record", 40)]);
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
