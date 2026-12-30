#![forbid(unsafe_code)]
use core::cell::RefCell;
use core::num::NonZeroU32;
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.events }
    import rust fn select(value: i64) -> i64
        effects { host.events } failure infallible;
    import rust fn allow(value: i64) -> bool
        effects { host.events } failure infallible;
    import rust fn record(value: i64) -> ()
        effects { host.events } failure infallible;
    fn apply(value: i64) -> i64 uses { host.events } {
        let score = match select(value) + 1 {
            1 | 2 if allow(value) => { record(7); 40 },
            1 | 2 => { record(0); 0 },
            _ => 0,
        };
        let next = score + 1;
        record(next);
        score + 2
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let events = RefCell::new(Vec::new());
    let host = || math::Functions {
        select: |value: i64| {
            events.borrow_mut().push(("select", value));
            value
        },
        allow: |value: i64| {
            events.borrow_mut().push(("allow", value));
            value == 0
        },
        record: |value: i64| events.borrow_mut().push(("record", value)),
    };
    assert!(matches!(
        math::NativeRustSdk::new(host(), &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert!(events.borrow().is_empty());
    let mut sdk = math::NativeRustSdk::new(host(), &["host.events"])?;
    assert_eq!(sdk.apply(1)?, 2);
    assert_eq!(
        events.take(),
        [("select", 1), ("allow", 1), ("record", 0), ("record", 1)]
    );
    assert_eq!(sdk.apply(9)?, 2);
    assert_eq!(events.take(), [("select", 9), ("record", 1)]);
    assert_eq!(
        sdk.apply(i64::MAX),
        Err(math::NativeRustSdkCallError::Semantic {
            domain_id: "semaprax.native-rust-semantics.v1",
            class: math::NativeRustSdkStatusClass::Semantic,
            code: NonZeroU32::new(2).unwrap(),
            retryable: false,
        })
    );
    assert_eq!(events.take(), [("select", i64::MAX)]);
    let answer = sdk.apply(0)?;
    assert_eq!(
        events.take(),
        [("select", 0), ("allow", 0), ("record", 7), ("record", 41)]
    );
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
