#![forbid(unsafe_code)]
use core::cell::RefCell;
use core::num::NonZeroU32;
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.events }
    import rust fn before(value: i64) -> i64
        effects { host.events }
        failure infallible;
    import rust fn allow(value: i64) -> bool
        effects { host.events }
        failure infallible;
    import rust fn chosen(value: i64) -> i64
        effects { host.events }
        failure infallible;
    fn apply(value: i64) -> i64 uses { host.events } {
        before(value) + 1 + (match value { 0 | 1 if allow(value) => chosen(value), _ => 0 })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let events = RefCell::new(Vec::new());
    let host = || math::Functions {
        before: |value: i64| {
            events.borrow_mut().push(("before", value));
            value
        },
        allow: |value: i64| {
            events.borrow_mut().push(("allow", value));
            value == 0
        },
        chosen: |value: i64| {
            events.borrow_mut().push(("chosen", value));
            41
        },
    };
    assert!(matches!(
        math::NativeRustSdk::new(host(), &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert!(events.borrow().is_empty());
    let mut sdk = math::NativeRustSdk::new(host(), &["host.events"])?;
    assert_eq!(sdk.apply(3)?, 4);
    assert_eq!(events.take(), [("before", 3)]);
    assert_eq!(sdk.apply(1)?, 2);
    assert_eq!(events.take(), [("before", 1), ("allow", 1)]);
    assert_eq!(
        sdk.apply(i64::MAX),
        Err(math::NativeRustSdkCallError::Semantic {
            domain_id: "semaprax.native-rust-semantics.v1",
            class: math::NativeRustSdkStatusClass::Semantic,
            code: NonZeroU32::new(2).unwrap(),
            retryable: false,
        })
    );
    assert_eq!(events.take(), [("before", i64::MAX)]);
    let answer = sdk.apply(0)?;
    assert_eq!(events.take(), [("before", 0), ("allow", 0), ("chosen", 0)]);
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
