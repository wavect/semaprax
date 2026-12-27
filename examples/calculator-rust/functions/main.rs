use core::num::NonZeroU32;
use semaprax_generated_native_rust_sdk::{
    Functions, ImportError, NativeRustSdk, NativeRustSdkAdmissionError, NativeRustSdkCallError,
    NativeRustSdkStatusClass,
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

type Error = Box<dyn std::error::Error + Send + Sync>;

fn propagate<T, E: std::error::Error + Send + Sync + 'static>(
    result: Result<T, E>,
) -> Result<T, Error> {
    Ok(result?)
}

fn failure<T, E: std::error::Error + Send + Sync + 'static>(result: Result<T, E>, text: &str) -> E {
    let error = propagate(result).err().expect("expected failure");
    assert_eq!(error.to_string(), text);
    *error.downcast::<E>().unwrap()
}

fn main() -> Result<(), Error> {
    for missing_or_extra in [&[][..], &["host.math", "host.other"][..]] {
        assert_eq!(
            failure(
                NativeRustSdk::new(Functions { double, adjust }, missing_or_extra),
                "native SDK capabilities rejected",
            ),
            NativeRustSdkAdmissionError
        );
    }
    assert_eq!(
        failure(adjust(-1), "import failed (code=17, retryable=true)"),
        ImportError {
            code: NonZeroU32::new(17).unwrap(),
            retryable: true,
        }
    );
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
        )?;
        assert_eq!(sdk.apply(20)?, 42);
        for value in [-1, 0] {
            assert_eq!(
                failure(
                    sdk.apply(value),
                    &format!("native call failed (domain=host.math.v1, class=Import, code=17, retryable={})", value < 0),
                ),
                NativeRustSdkCallError::Semantic {
                    domain_id: "host.math.v1",
                    code: NonZeroU32::new(17).unwrap(),
                    class: NativeRustSdkStatusClass::Import,
                    retryable: value < 0,
                }
            );
        }
        assert_eq!(
            failure(
                sdk.apply(i64::MAX / 2),
                "native call failed (domain=host.math.v1, class=Import, code=18, retryable=false)",
            ),
            NativeRustSdkCallError::Semantic {
                domain_id: "host.math.v1",
                code: NonZeroU32::new(18).unwrap(),
                class: NativeRustSdkStatusClass::Import,
                retryable: false,
            }
        );
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let panic_result = sdk.apply(i64::MAX);
        std::panic::set_hook(hook);
        assert_eq!(
            failure(panic_result, "native host panicked"),
            NativeRustSdkCallError::HostPanicked
        );
        assert_eq!(sdk.apply(20), Ok(42));
    }
    assert_eq!(calls, 5);
    std::io::stdout().lock().write_all(b"42\n")?;
    Ok(())
}
