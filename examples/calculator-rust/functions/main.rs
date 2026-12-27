use core::num::NonZeroU32;
use semaprax_generated_native_rust_sdk::{
    Functions, ImportError, NativeRustSdk, NativeRustSdkCallError, NativeRustSdkStatusClass,
};
use std::io::Write as _;

fn double(value: i64) -> i64 {
    value.checked_mul(2).expect("deliberate host overflow")
}

fn adjust(value: i64) -> Result<i64, ImportError> {
    if value <= 0 {
        return Err(ImportError {
            code: NonZeroU32::new(17).unwrap(),
            retryable: value < 0,
        });
    }
    value.checked_add(2).ok_or_else(|| ImportError {
        code: NonZeroU32::new(18).unwrap(),
        retryable: false,
    })
}

fn main() {
    for missing_or_extra in [&[][..], &["host.math", "host.other"][..]] {
        assert!(NativeRustSdk::new(Functions { double, adjust }, missing_or_extra).is_err());
    }
    let mut calls = 0;
    {
        let mut sdk = NativeRustSdk::new(
            Functions {
                double,
                adjust: |value| {
                    calls += 1;
                    adjust(value)
                },
            },
            &["host.math"],
        )
        .unwrap();
        assert_eq!(sdk.apply(20), Ok(42));
        for value in [-1, 0] {
            assert_eq!(
                sdk.apply(value),
                Err(NativeRustSdkCallError::Semantic {
                    domain_id: "host.math.v1",
                    code: NonZeroU32::new(17).unwrap(),
                    class: NativeRustSdkStatusClass::Import,
                    retryable: value < 0,
                })
            );
        }
        assert_eq!(
            sdk.apply(i64::MAX / 2),
            Err(NativeRustSdkCallError::Semantic {
                domain_id: "host.math.v1",
                code: NonZeroU32::new(18).unwrap(),
                class: NativeRustSdkStatusClass::Import,
                retryable: false,
            })
        );
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let failure = sdk.apply(i64::MAX);
        std::panic::set_hook(hook);
        assert_eq!(failure, Err(NativeRustSdkCallError::HostPanicked));
        assert_eq!(sdk.apply(20), Ok(42));
    }
    assert_eq!(calls, 5);
    std::io::stdout().lock().write_all(b"42\n").unwrap();
}
