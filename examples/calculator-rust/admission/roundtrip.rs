#![forbid(unsafe_code)]

mod measure;

use semaprax_generated_native_rust_sdk::{
    bind_host, ImportError, NativeRustSdk, NativeRustSdkAdmissionError, NativeRustSdkCallError,
    NativeRustSdkStatusClass, RustHost,
};
use std::hint::black_box;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

const GRANTS: &[&str] = &["host.math"];

#[derive(Default)]
struct Host {
    doubles: i64,
    adjustments: i64,
}

impl RustHost for Host {
    fn double(&mut self, value: i64) -> i64 {
        self.doubles += 1;
        value.checked_mul(2).unwrap()
    }

    fn adjust(&mut self, value: i64) -> Result<i64, ImportError> {
        self.adjustments += 1;
        if value < 0 {
            return Err(ImportError {
                code: NonZeroU32::new(17).unwrap(),
                retryable: true,
            });
        }
        Ok(value.checked_add(2).unwrap())
    }
}

fn controls() {
    let mut host = Host::default();
    for grants in [&[][..], &["host.math", "host.other"][..]] {
        assert!(matches!(
            NativeRustSdk::new(bind_host(&mut host), grants),
            Err(NativeRustSdkAdmissionError)
        ));
    }
    assert_eq!((host.doubles, host.adjustments), (0, 0));
    {
        let mut sdk = NativeRustSdk::new(bind_host(&mut host), GRANTS).unwrap();
        assert_eq!(
            sdk.apply(-1),
            Err(NativeRustSdkCallError::Semantic {
                domain_id: "host.math.v1",
                code: NonZeroU32::new(17).unwrap(),
                class: NativeRustSdkStatusClass::Import,
                retryable: true,
            })
        );
        assert_eq!(sdk.apply(20), Ok(42));
    }
    assert_eq!((host.doubles, host.adjustments), (2, 2));
}

fn apply_all(calls: i64, mut apply: impl FnMut(i64) -> i64) -> (i64, i64) {
    let mut checksum = 0;
    let mut differences = 0;
    for value in 1..=calls {
        let result = black_box(apply(black_box(value)));
        checksum += result;
        differences |= result ^ (value * 2 + 2);
    }
    (checksum, differences)
}

fn main() {
    controls();
    measure::paired("roundtrip", |reuse: bool, calls: i64| -> (Duration, i64) {
        let mut host = Host::default();
        let start = Instant::now();
        let (checksum, differences) = if reuse {
            let mut sdk = NativeRustSdk::new(bind_host(&mut host), black_box(GRANTS)).unwrap();
            apply_all(calls, |value| sdk.apply(value).unwrap())
        } else {
            apply_all(calls, |value| {
                let mut sdk = NativeRustSdk::new(bind_host(&mut host), black_box(GRANTS)).unwrap();
                sdk.apply(value).unwrap()
            })
        };
        let elapsed = start.elapsed();
        assert_eq!(differences, 0);
        assert_eq!(checksum, calls * (calls + 3));
        assert_eq!((host.doubles, host.adjustments), (calls, calls));
        (elapsed, checksum)
    });
}
