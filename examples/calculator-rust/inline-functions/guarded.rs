#![forbid(unsafe_code)]
use core::cell::RefCell;
use core::num::NonZeroU32;
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.events }
    import rust fn allow(value: i64) -> bool
        effects { host.events }
        failure status "host.events.v1";
    import rust fn record(value: i64) -> ()
        effects { host.events }
        failure infallible;
    fn apply(tag: i64) -> i64 uses { host.events } {
        match tag {
            1 | 2 | 3 if allow(tag) => { record(42); 42 },
            1 | 2 | 3 => { record(0); 0 },
            _ if tag < 0 => { record(-1); -1 },
            _ => 0,
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let events = RefCell::new(Vec::new());
    let code = NonZeroU32::new(17).unwrap();
    let host = || math::Functions {
        allow: |value: i64| {
            events.borrow_mut().push(("allow", value));
            if value == 3 {
                return Err(math::ImportError {
                    code,
                    retryable: false,
                });
            }
            Ok(value == 1)
        },
        record: |value: i64| events.borrow_mut().push(("record", value)),
    };
    assert!(matches!(
        math::NativeRustSdk::new(host(), &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert!(events.borrow().is_empty());
    let mut sdk = math::NativeRustSdk::new(host(), &["host.events"])?;
    assert_eq!(sdk.apply(2)?, 0);
    assert_eq!(events.take(), [("allow", 2), ("record", 0)]);
    assert_eq!(sdk.apply(-7)?, -1);
    assert_eq!(events.take(), [("record", -1)]);
    assert_eq!(sdk.apply(9)?, 0);
    assert!(events.borrow().is_empty());
    assert_eq!(
        sdk.apply(3),
        Err(math::NativeRustSdkCallError::Semantic {
            domain_id: "host.events.v1",
            class: math::NativeRustSdkStatusClass::Import,
            code,
            retryable: false,
        })
    );
    assert_eq!(events.take(), [("allow", 3)]);
    let answer = sdk.apply(1)?;
    assert_eq!(events.take(), [("allow", 1), ("record", 42)]);
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
