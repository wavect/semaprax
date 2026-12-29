#![forbid(unsafe_code)]
use core::cell::RefCell;
use core::num::NonZeroU32;
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.events }
    import rust fn record(value: i64) -> ()
        effects { host.events }
        failure status "host.events.v1";
    import rust fn notify(value: i64) -> unit
        effects { host.events }
        failure infallible;
    fn apply(value: i64) -> i64 uses { host.events } {
        let result_value = if value == 0 {
            40
        } else {
            record(value);
            let adjusted = value + 1;
            if adjusted > 1 {
                notify(adjusted);
                adjusted
            } else {
                0
            }
        };
        result_value + 2
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let events = RefCell::new(Vec::new());
    let code = NonZeroU32::new(17).unwrap();
    let host = || math::Functions {
        record: |value: i64| {
            events.borrow_mut().push(("record", value));
            if value < 0 {
                return Err(math::ImportError {
                    code,
                    retryable: false,
                });
            }
            Ok(())
        },
        notify: |value: i64| events.borrow_mut().push(("notify", value)),
    };
    assert!(matches!(
        math::NativeRustSdk::new(host(), &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert!(events.borrow().is_empty());

    let mut sdk = math::NativeRustSdk::new(host(), &["host.events"])?;
    assert_eq!(sdk.apply(0)?, 42);
    assert!(events.borrow().is_empty());

    assert_eq!(
        sdk.apply(-1),
        Err(math::NativeRustSdkCallError::Semantic {
            domain_id: "host.events.v1",
            class: math::NativeRustSdkStatusClass::Import,
            code,
            retryable: false,
        })
    );
    assert_eq!(events.take(), [("record", -1)]);

    let answer = sdk.apply(39)?;
    assert_eq!(events.take(), [("record", 39), ("notify", 40)]);
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
