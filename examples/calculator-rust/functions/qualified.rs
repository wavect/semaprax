#![forbid(unsafe_code)]

use core::num::NonZeroU32;
use semaprax_generated_native_rust_sdk::{
    remaining_crossings, ImportError, NativeRustSdk, NativeRustSdkAdmissionError,
    NativeRustSdkCallError, NativeRustSdkImportResult, NativeRustSdkImports,
    NativeRustSdkStatusClass, QualifiedCallbacks, QualifiedFunctions,
};

#[derive(Default)]
struct Host {
    calls: Vec<(&'static str, i64)>,
}

impl Host {
    fn double(&mut self, n: i64) -> NativeRustSdkImportResult<i64> {
        self.calls.push(("left", n));
        n.checked_mul(2).map_or(
            NativeRustSdkImportResult::HostFailure,
            NativeRustSdkImportResult::Success,
        )
    }

    fn adjust(&mut self, n: i64) -> NativeRustSdkImportResult<i64> {
        self.calls.push(("right", n));
        n.checked_add(2).map_or(
            NativeRustSdkImportResult::HostFailure,
            NativeRustSdkImportResult::Success,
        )
    }
}

// Both adapters borrow the same host and delegate to the same methods.
struct Encoded<'a>(&'a mut Host);

impl NativeRustSdkImports for Encoded<'_> {
    fn spx_left_dot_read(&mut self, arg_0: i64) -> NativeRustSdkImportResult<i64> {
        self.0.double(arg_0)
    }

    fn spx_right_dot_read(&mut self, arg_0: i64) -> NativeRustSdkImportResult<i64> {
        self.0.adjust(arg_0)
    }
}

fn qualified(host: &mut Host) -> impl NativeRustSdkImports + '_ {
    QualifiedCallbacks {
        spx_left_dot_read: Host::double,
        spx_right_dot_read: Host::adjust,
    }
    .with_state(host)
}

fn exercise(host: impl NativeRustSdkImports) {
    let mut sdk = NativeRustSdk::new(host, &["host.math"]).unwrap();
    // Failure in the first import skips the second. Neither failure
    // invalidates the bridge or rolls back previous host calls.
    assert_eq!(sdk.apply(i64::MAX), Err(NativeRustSdkCallError::HostFailed));
    assert_eq!(remaining_crossings(&sdk), 4094);
    assert_eq!(
        sdk.apply(i64::MAX / 2),
        Err(NativeRustSdkCallError::HostFailed)
    );
    assert_eq!(remaining_crossings(&sdk), 4091);
    assert_eq!(sdk.apply(20), Ok(42));
    assert_eq!(remaining_crossings(&sdk), 4088);
}

fn main() {
    let mut host = Host::default();
    assert!(matches!(
        NativeRustSdk::new(qualified(&mut host), &[]),
        Err(NativeRustSdkAdmissionError)
    ));
    assert!(host.calls.is_empty());
    exercise(qualified(&mut host));
    assert_eq!(
        host.calls,
        [
            ("left", i64::MAX),
            ("left", i64::MAX / 2),
            ("right", i64::MAX - 1),
            ("left", 20),
            ("right", 40),
        ]
    );
    let mut baseline = Host::default();
    exercise(Encoded(&mut baseline));
    assert_eq!(baseline.calls, host.calls);

    let code = NonZeroU32::new(17).unwrap();
    let mut calls = 0;
    {
        let functions = QualifiedFunctions {
            spx_left_dot_read: |count: &mut usize, n: i64| {
                *count += 1;
                n.checked_mul(2).expect("doubling exceeded i64")
            },
            spx_right_dot_read: |count: &mut usize, n: i64| {
                *count += 1;
                n.checked_add(2).filter(|_| n >= 0).ok_or(ImportError {
                    code,
                    retryable: false,
                })
            },
        };
        let mut sdk = NativeRustSdk::new(functions.with_state(&mut calls), &["host.math"]).unwrap();
        assert_eq!(
            sdk.apply(-1),
            Err(NativeRustSdkCallError::Semantic {
                domain_id: "host.math.v1",
                class: NativeRustSdkStatusClass::Import,
                code,
                retryable: false,
            })
        );
        assert_eq!(sdk.apply(20), Ok(42));
    }
    assert_eq!(calls, 4);
    println!("42");
}
