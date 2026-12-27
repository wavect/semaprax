use core::num::NonZeroU32;
use std::io::Write as _;

use semaprax_generated_native_rust_sdk::{
    Callbacks, NativeRustSdk, NativeRustSdkCallError, NativeRustSdkImportResult,
    NativeRustSdkImports, NativeRustSdkStatusClass,
};

const OUTPUT: &[u8] = b"42\n";

struct Host {
    mode: u8,
}

impl NativeRustSdkImports for Host {
    fn spx_calculator_dot_callback_dot_adjust(
        &mut self,
        value: i64,
    ) -> NativeRustSdkImportResult<i64> {
        match self.mode {
            0 => NativeRustSdkImportResult::Success(value + 1),
            1 => NativeRustSdkImportResult::Status {
                code: NonZeroU32::new(7).unwrap(),
                class: NativeRustSdkStatusClass::Import,
                retryable: true,
            },
            2 => NativeRustSdkImportResult::HostFailure,
            3 => panic!("caught callback panic"),
            _ => NativeRustSdkImportResult::Status {
                code: NonZeroU32::new(7).unwrap(),
                class: NativeRustSdkStatusClass::Semantic,
                retryable: false,
            },
        }
    }
}

fn main() {
    assert!(NativeRustSdk::new(Host { mode: 0 }, &["unexpected.capability"]).is_err());
    let mut calculator =
        NativeRustSdk::new(Host { mode: 0 }, &[]).expect("admit generated callback SDK");
    assert_eq!(
        calculator.spx_calculator_dot_callback_dot_apply(19, 22),
        Ok(42)
    );
    let mut status = NativeRustSdk::new(Host { mode: 1 }, &[]).unwrap();
    assert_eq!(
        status.spx_calculator_dot_callback_dot_apply(19, 22),
        Err(NativeRustSdkCallError::Semantic {
            domain_id: "calculator.callback.v1",
            code: NonZeroU32::new(7).unwrap(),
            class: NativeRustSdkStatusClass::Import,
            retryable: true,
        })
    );
    let mut failed = NativeRustSdk::new(Host { mode: 2 }, &[]).unwrap();
    assert_eq!(
        failed.spx_calculator_dot_callback_dot_apply(19, 22),
        Err(NativeRustSdkCallError::HostFailed)
    );
    std::panic::set_hook(Box::new(|_| {}));
    let mut panicked = NativeRustSdk::new(Host { mode: 3 }, &[]).unwrap();
    assert_eq!(
        panicked.spx_calculator_dot_callback_dot_apply(19, 22),
        Err(NativeRustSdkCallError::HostPanicked)
    );
    let mut wrong_class = NativeRustSdk::new(Host { mode: 4 }, &[]).unwrap();
    assert_eq!(
        wrong_class.spx_calculator_dot_callback_dot_apply(19, 22),
        Err(NativeRustSdkCallError::AdapterRejected)
    );
    fn plus_one(value: i64) -> NativeRustSdkImportResult<i64> {
        NativeRustSdkImportResult::Success(value + 1)
    }
    let mut plain = NativeRustSdk::new(Callbacks { adjust: plus_one }, &[]).unwrap();
    assert_eq!(plain.apply(19, 22), Ok(42));

    let mut seen = [0i64; 3];
    let mut calls = 0;
    {
        let mut sdk = NativeRustSdk::new(
            Callbacks {
                adjust: |value| {
                    seen[calls] = value;
                    calls += 1;
                    match value {
                        41 => NativeRustSdkImportResult::Success(value + 1),
                        0 => NativeRustSdkImportResult::HostFailure,
                        _ => panic!("caught closure panic"),
                    }
                },
            },
            &[],
        )
        .unwrap();
        assert_eq!(sdk.apply(19, 22), Ok(42));
        assert_eq!(
            sdk.apply(i64::MAX, 1),
            Err(NativeRustSdkCallError::Semantic {
                domain_id: "semaprax.native-rust-semantics.v1",
                code: NonZeroU32::new(2).unwrap(),
                class: NativeRustSdkStatusClass::Semantic,
                retryable: false,
            })
        );
        assert_eq!(sdk.apply(-1, 1), Err(NativeRustSdkCallError::HostFailed));
        assert_eq!(sdk.apply(1, 2), Err(NativeRustSdkCallError::HostPanicked));
    }
    assert_eq!(calls, 3);
    assert_eq!(seen, [41, 0, 3]);

    let mut history = [0i64; 4];
    let mut count = 0;
    {
        let mut sdk = NativeRustSdk::new(
            Callbacks {
                adjust: |value| {
                    history[count] = value;
                    count += 1;
                    if value == 0 {
                        NativeRustSdkImportResult::Status {
                            code: NonZeroU32::new(7).unwrap(),
                            class: NativeRustSdkStatusClass::Import,
                            retryable: true,
                        }
                    } else {
                        NativeRustSdkImportResult::Success(value + count as i64)
                    }
                },
            },
            &[],
        )
        .unwrap();
        {
            let mut apply = sdk.apply_callback();
            let mut pairs = [(19, 22), (20, 20), (1, -1), (12, 26)].into_iter();
            let mut delivered = [0i64; 2];
            let result = pairs.by_ref().enumerate().try_for_each(|(i, (a, b))| {
                let value = apply(a, b)?;
                delivered[i] = value;
                Ok::<(), NativeRustSdkCallError>(())
            });
            assert_eq!(delivered, [42, 42]);
            assert_eq!(
                result,
                Err(NativeRustSdkCallError::Semantic {
                    domain_id: "calculator.callback.v1",
                    code: NonZeroU32::new(7).unwrap(),
                    class: NativeRustSdkStatusClass::Import,
                    retryable: true,
                })
            );
            assert_eq!(pairs.next(), Some((12, 26)));
        }
        assert_eq!(sdk.apply(12, 26), Ok(42));
    }
    assert_eq!(count, 4);
    assert_eq!(history, [41, 40, 0, 38]);

    let mut stdout = std::io::stdout().lock();
    stdout.write_all(OUTPUT).unwrap();
    stdout.flush().unwrap();
}
