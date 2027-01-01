#![forbid(unsafe_code)]
use core::num::NonZeroU32;
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.math }
    state crate::Host;
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure status "host.math.v1" bind crate::Host::twice;
    import rust fn notify(value: i64) -> ()
        effects { host.math }
        failure infallible bind { |host, x| host.events.push(x) };
    fn apply(value: i64) -> i64 uses { host.math } {
        let result_value = twice(value);
        notify(result_value);
        result_value + 2
    }
}

struct Host {
    events: Vec<i64>,
}

impl Host {
    fn twice(&mut self, value: i64) -> Result<i64, math::ImportError> {
        self.events.push(value);
        value.checked_mul(2).ok_or(math::ImportError {
            code: NonZeroU32::new(17).unwrap(),
            retryable: false,
        })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut host = Host { events: Vec::new() };
    assert!(matches!(
        math::connect(&mut host, &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    assert!(host.events.is_empty());

    {
        // Only the host stays borrowed after admission.
        let mut sdk = math::connect(&mut host, &[String::from("host.math").as_str()])?;
        assert_eq!(
            sdk.apply(i64::MAX),
            Err(math::NativeRustSdkCallError::Semantic {
                domain_id: "host.math.v1",
                class: math::NativeRustSdkStatusClass::Import,
                code: NonZeroU32::new(17).unwrap(),
                retryable: false,
            })
        );
    }
    assert_eq!(host.events, [i64::MAX]);
    let answer = {
        let mut sdk = math::connect(&mut host, &["host.math"])?;
        sdk.apply(20)?
    };
    assert_eq!(host.events, [i64::MAX, 20, 40]);
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
