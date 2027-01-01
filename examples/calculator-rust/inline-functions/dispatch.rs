#![forbid(unsafe_code)]
use core::cell::RefCell;
use core::num::NonZeroU32;
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.events }
    import rust fn select(value: i64) -> i64
        effects { host.events }
        failure infallible;
    import rust fn record(value: i64) -> ()
        effects { host.events }
        failure infallible;
    fn lowest(value: i64) -> bool {
        match value { -9223372036854775808 => true, _ => false }
    }
    fn choose(flag: bool) -> i64 {
        match flag { true => 42, _ => 0 }
    }
    fn apply(value: i64) -> i64 uses { host.events } {
        let tag = select(value);
        match tag {
            -1 => { record(-1); 1 / (tag + 1) },
            0 => { record(0); 42 },
            _ => { record(tag); tag + 2 },
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let events = RefCell::new(Vec::new());
    let host = || math::Functions {
        select: |value: i64| {
            events.borrow_mut().push(("select", value));
            value
        },
        record: |value: i64| events.borrow_mut().push(("record", value)),
    };
    assert!(matches!(
        math::NativeRustSdk::new(host(), &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert!(events.borrow().is_empty());
    let mut sdk = math::NativeRustSdk::new(host(), &["host.events"])?;
    let sdk_low = sdk.lowest(i64::MIN)?;
    assert_eq!(sdk.choose(sdk_low)?, 42);
    assert!(!sdk.lowest(i64::MAX)?);
    assert_eq!(sdk.choose(false)?, 0);
    assert_eq!(sdk.apply(0)?, 42);
    assert_eq!(events.take(), [("select", 0), ("record", 0)]);
    assert_eq!(
        sdk.apply(-1),
        Err(math::NativeRustSdkCallError::Semantic {
            domain_id: "semaprax.native-rust-semantics.v1",
            class: math::NativeRustSdkStatusClass::Semantic,
            code: NonZeroU32::new(5).unwrap(),
            retryable: false,
        })
    );
    assert_eq!(events.take(), [("select", -1), ("record", -1)]);
    let answer = sdk.apply(40)?;
    assert_eq!(events.take(), [("select", 40), ("record", 40)]);
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
