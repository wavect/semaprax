use core::num::NonZeroU32;
use semaprax_generated_native_rust_sdk::{
    bind_host, checked_callback, named, preflight, Callbacks, Functions, ImportError,
    NativeRustSdk, NativeRustSdkAdmissionError, NativeRustSdkCallError, NativeRustSdkImportResult,
    NativeRustSdkImports, NativeRustSdkStatusClass, RustHost,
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

#[derive(Default)]
struct Host {
    events: [(&'static str, i64); 14],
    count: usize,
}

impl Host {
    fn record(&mut self, method: &'static str, value: i64) {
        self.events[self.count] = (method, value);
        self.count += 1;
    }

    fn callback_double(&mut self, value: i64) -> NativeRustSdkImportResult<i64> {
        self.record("double", value);
        if value == 0 {
            return NativeRustSdkImportResult::HostFailure;
        }
        if value == -5 {
            // Even an Import status needs a declared failure domain.
            return NativeRustSdkImportResult::Status {
                code: NonZeroU32::new(23).unwrap(),
                class: NativeRustSdkStatusClass::Import,
                retryable: true,
            };
        }
        NativeRustSdkImportResult::Success(double(value))
    }

    fn callback_adjust(&mut self, value: i64) -> NativeRustSdkImportResult<i64> {
        self.record("adjust", value);
        if value < 0 {
            return NativeRustSdkImportResult::Status {
                code: NonZeroU32::new(23).unwrap(),
                class: match value {
                    -2 => NativeRustSdkStatusClass::Import,
                    -4 => NativeRustSdkStatusClass::Semantic,
                    -6 => NativeRustSdkStatusClass::Contract,
                    _ => NativeRustSdkStatusClass::Adapter,
                },
                retryable: true,
            };
        }
        match value.checked_add(2) {
            Some(result) => NativeRustSdkImportResult::Success(result),
            None => NativeRustSdkImportResult::HostFailure,
        }
    }
}

impl RustHost for Host {
    fn double(&mut self, value: i64) -> i64 {
        self.record("double", value);
        double(value)
    }

    fn adjust(&mut self, value: i64) -> Result<i64, ImportError> {
        self.record("adjust", value);
        adjust(value)
    }
}

fn named_callback_arguments() -> Result<(), Error> {
    use semaprax_generated_native_rust_sdk::{callback_args, remaining_crossings};

    let functions = Functions {
        double: callback_args::double::bind(|args| double(args.value)),
        adjust: callback_args::adjust::bind(|args| adjust(args.value)),
    };
    let mut sdk = NativeRustSdk::new(functions, &["host.math"])?;
    assert_eq!(sdk.apply(20)?, 42);
    assert_eq!(remaining_crossings(&sdk), 4093);

    let mut host = Host::default();
    {
        let callbacks = Callbacks {
            double: callback_args::double::bind_with_state(|s: &mut Host, args| {
                s.callback_double(args.value)
            }),
            adjust: callback_args::adjust::bind_with_state(|s: &mut Host, args| {
                s.callback_adjust(args.value)
            }),
        };
        let mut sdk = NativeRustSdk::new(callbacks.with_state(&mut host), &["host.math"])?;
        assert_eq!(sdk.apply(0), Err(NativeRustSdkCallError::HostFailed));
        assert_eq!(sdk.apply(20)?, 42);
        assert_eq!(remaining_crossings(&sdk), 4091);
    }
    assert_eq!(
        &host.events[..host.count],
        &[("double", 0), ("double", 20), ("adjust", 40)]
    );
    Ok(())
}

fn shared_callbacks() -> Result<(), Error> {
    let mut host = Host::default();
    let callbacks = || Callbacks {
        double: Host::callback_double,
        adjust: Host::callback_adjust,
    };
    assert!(matches!(
        NativeRustSdk::new(callbacks().with_state(&mut host), &[]),
        Err(NativeRustSdkAdmissionError)
    ));
    assert_eq!(host.count, 0);
    {
        let mut sdk = NativeRustSdk::new(callbacks().with_state(&mut host), &["host.math"])?;
        assert_eq!(
            failure(sdk.apply(0), "native host failed"),
            NativeRustSdkCallError::HostFailed
        );
        assert_eq!(
            failure(
                sdk.apply(-1),
                "native call failed (domain=host.math.v1, class=Import, code=23, retryable=true)",
            ),
            NativeRustSdkCallError::Semantic {
                domain_id: "host.math.v1",
                code: NonZeroU32::new(23).unwrap(),
                class: NativeRustSdkStatusClass::Import,
                retryable: true,
            }
        );
        for value in [-2, -3, -4, -5] {
            assert_eq!(
                failure(sdk.apply(value), "native adapter rejected call"),
                NativeRustSdkCallError::AdapterRejected
            );
        }
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let result = sdk.apply(i64::MAX);
        std::panic::set_hook(hook);
        assert_eq!(result, Err(NativeRustSdkCallError::HostPanicked));
        assert_eq!(sdk.apply(20)?, 42);
    }
    assert_eq!(
        &host.events[..host.count],
        &[
            ("double", 0),
            ("double", -1),
            ("adjust", -2),
            ("double", -2),
            ("adjust", -4),
            ("double", -3),
            ("adjust", -6),
            ("double", -4),
            ("adjust", -8),
            ("double", -5),
            ("double", i64::MAX),
            ("double", 20),
            ("adjust", 40),
        ]
    );
    let previous_count = host.count;
    {
        let mut next = NativeRustSdk::new(callbacks().with_state(&mut host), &["host.math"])?;
        assert_eq!(next.apply(0), Err(NativeRustSdkCallError::HostFailed));
    }
    assert_eq!(&host.events[previous_count..host.count], &[("double", 0)]);
    Ok(())
}

fn exercise_methods(mut sdk: NativeRustSdk<impl NativeRustSdkImports>) -> Result<(), Error> {
    assert_eq!(sdk.apply(20)?, 42);
    assert_eq!(
        sdk.apply(-1),
        Err(NativeRustSdkCallError::Semantic {
            domain_id: "host.math.v1",
            code: NonZeroU32::new(17).unwrap(),
            class: NativeRustSdkStatusClass::Import,
            retryable: true,
        })
    );
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = sdk.apply(i64::MAX);
    std::panic::set_hook(hook);
    assert_eq!(result, Err(NativeRustSdkCallError::HostPanicked));
    assert_eq!(sdk.apply(20)?, 42);
    Ok(())
}

fn check_order(host: &Host) {
    assert_eq!(
        &host.events[..host.count],
        &[
            ("double", 20),
            ("adjust", 40),
            ("double", -1),
            ("adjust", -2),
            ("double", i64::MAX),
            ("double", 20),
            ("adjust", 40),
        ]
    );
}

fn check_reuse(host: &Host) {
    assert_eq!(
        &host.events[7..host.count],
        &[("double", 5), ("adjust", 10)]
    );
}

fn named_host() -> Result<(), Error> {
    let mut host = Host::default();
    for grants in [&[][..], &["host.math", "host.other"][..]] {
        assert!(matches!(
            NativeRustSdk::new(bind_host(&mut host), grants),
            Err(NativeRustSdkAdmissionError)
        ));
    }
    assert_eq!(host.count, 0);
    exercise_methods(NativeRustSdk::new(bind_host(&mut host), &["host.math"])?)?;
    check_order(&host);
    {
        let receiver: &mut dyn RustHost = &mut host;
        let mut sdk = NativeRustSdk::new(bind_host(receiver), &["host.math"])?;
        assert_eq!(sdk.apply(5)?, 12);
    }
    check_reuse(&host);
    Ok(())
}

fn crossing_budget() -> Result<(), Error> {
    use semaprax_generated_native_rust_sdk::remaining_crossings;

    use std::cell::Cell;

    struct Counts<'a> {
        doubles: usize,
        adjustments: usize,
        last: i64,
        effects: &'a Cell<usize>,
    }
    impl RustHost for Counts<'_> {
        fn double(&mut self, value: i64) -> i64 {
            self.effects.set(self.effects.get() + 1);
            self.doubles += 1;
            self.last = value;
            double(value)
        }

        fn adjust(&mut self, value: i64) -> Result<i64, ImportError> {
            self.effects.set(self.effects.get() + 1);
            self.adjustments += 1;
            adjust(value)
        }
    }

    let effects = Cell::new(0);
    let mut host = Counts {
        doubles: 0,
        adjustments: 0,
        last: 0,
        effects: &effects,
    };
    let mut other = Host::default();
    let mut independent = NativeRustSdk::new(bind_host(&mut other), &["host.math"])?;
    {
        let mut sdk = NativeRustSdk::new(bind_host(&mut host), &["host.math"])?;
        assert_eq!(remaining_crossings(&sdk), 4096);
        assert!(matches!(
            sdk.apply(-1),
            Err(NativeRustSdkCallError::Semantic {
                domain_id: "host.math.v1",
                class: NativeRustSdkStatusClass::Import,
                retryable: true,
                code,
            }) if code.get() == 17
        ));
        assert_eq!(remaining_crossings(&sdk), 4093);
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let result = sdk.apply(i64::MAX);
        std::panic::set_hook(hook);
        assert_eq!(result, Err(NativeRustSdkCallError::HostPanicked));
        assert_eq!(remaining_crossings(&sdk), 4091);
        for _ in 0..1362 {
            assert_eq!(sdk.apply(20)?, 42);
        }
        assert_eq!(remaining_crossings(&sdk), 5);
        {
            let before = effects.get();
            let mut apply = checked_callback::apply(&mut sdk);
            assert_eq!(apply(20), Ok(42));
            assert_eq!(effects.get(), before + 2);
            assert_eq!(
                apply(7),
                Err(preflight::PreflightError::Insufficient {
                    required: 3,
                    remaining: 2,
                })
            );
            assert_eq!(effects.get(), before + 2);
        }
        // Only entry and double fit. A rejection can follow a host effect.
        assert_eq!(remaining_crossings(&sdk), 2);
        let before = effects.get();
        assert!(matches!(
            preflight::apply(&mut sdk, 7),
            Err(preflight::PreflightError::Insufficient {
                required: 3,
                remaining: 2,
            })
        ));
        assert_eq!(remaining_crossings(&sdk), 2);
        assert_eq!(effects.get(), before);
        assert_eq!(
            named::apply { value: 20 }.call(&mut sdk),
            Err(preflight::PreflightError::Insufficient {
                required: 3,
                remaining: 2,
            })
        );
        assert_eq!(remaining_crossings(&sdk), 2);
        assert_eq!(effects.get(), before);
        assert_eq!(sdk.apply(7), Err(NativeRustSdkCallError::AdapterRejected));
        assert_eq!(effects.get(), before + 1);
        assert_eq!(remaining_crossings(&sdk), 0);
        assert_eq!(sdk.apply(9), Err(NativeRustSdkCallError::AdapterRejected));
        assert_eq!(remaining_crossings(&sdk), 0);
    }
    assert_eq!((host.doubles, host.adjustments, host.last), (1366, 1364, 7));
    assert_eq!(remaining_crossings(&independent), 4096);
    assert_eq!(independent.apply(20)?, 42);
    assert_eq!(remaining_crossings(&independent), 4093);
    {
        let mut sdk = independent;
        assert_eq!(named::apply { value: 20 }.call(&mut sdk)?, 42);
        assert_eq!(remaining_crossings(&sdk), 4090);
    }
    assert_eq!(
        &other.events[2..other.count],
        &[("double", 20), ("adjust", 40)]
    );
    Ok(())
}

fn preflight_exact_fit() -> Result<(), Error> {
    use semaprax_generated_native_rust_sdk::remaining_crossings;

    let callbacks = Callbacks {
        double: |value: i64| {
            if value == 0 {
                NativeRustSdkImportResult::HostFailure
            } else {
                NativeRustSdkImportResult::Success(double(value))
            }
        },
        adjust: |value: i64| match value.checked_add(2) {
            Some(result) => NativeRustSdkImportResult::Success(result),
            None => NativeRustSdkImportResult::HostFailure,
        },
    };
    let mut sdk = NativeRustSdk::new(callbacks, &["host.math"])?;
    // Two early failures consume entry and double each. The remaining
    // budget is divisible by three, the successful two-callback path.
    for _ in 0..2 {
        assert!(matches!(
            preflight::apply(&mut sdk, 0),
            Err(preflight::PreflightError::Call(
                NativeRustSdkCallError::HostFailed
            ))
        ));
    }
    assert_eq!(remaining_crossings(&sdk), 4092);
    {
        let mut apply = checked_callback::apply(&mut sdk);
        for _ in 0..3 {
            assert_eq!(
                apply(0),
                Err(preflight::PreflightError::Call(
                    NativeRustSdkCallError::HostFailed
                ))
            );
        }
    }
    assert_eq!(remaining_crossings(&sdk), 4086);
    for _ in 0..1361 {
        assert_eq!(sdk.apply(20)?, 42);
    }
    assert_eq!(remaining_crossings(&sdk), 3);
    assert!(matches!(preflight::apply(&mut sdk, 20), Ok(42)));
    assert_eq!(remaining_crossings(&sdk), 0);
    Ok(())
}

fn batch_calls() -> Result<(), Error> {
    use semaprax_generated_native_rust_sdk::{
        batch, batch::BatchError, batch_into, remaining_crossings,
    };
    use std::cell::RefCell;

    let events = RefCell::new(Vec::new());
    let callbacks = || Callbacks {
        double: |value: i64| {
            events.borrow_mut().push(("double", value));
            if value == 0 {
                NativeRustSdkImportResult::HostFailure
            } else {
                NativeRustSdkImportResult::Success(double(value))
            }
        },
        adjust: |value: i64| {
            events.borrow_mut().push(("adjust", value));
            NativeRustSdkImportResult::Success(value + 2)
        },
    };
    let mut sdk = NativeRustSdk::new(callbacks(), &["host.math"])?;
    let input = |value| named::apply { value };
    assert!(matches!(batch::apply(&mut sdk, &[]), Ok(v) if v.is_empty()));
    assert_eq!(remaining_crossings(&sdk), 4096);
    assert!(events.borrow().is_empty());

    assert!(matches!(
        batch::apply(&mut sdk, &[input(20), input(0), input(7)]),
        Err(BatchError::Call {
            completed,
            error: NativeRustSdkCallError::HostFailed,
        }) if completed == [42]
    ));
    assert_eq!(remaining_crossings(&sdk), 4091);
    assert_eq!(
        &*events.borrow(),
        &[("double", 20), ("adjust", 40), ("double", 0)]
    );

    // One more entry and failed double leave exactly 1363 complete calls.
    assert_eq!(sdk.apply(0), Err(NativeRustSdkCallError::HostFailed));
    let inputs: Vec<_> = (1..=1364).map(input).collect();
    assert!(matches!(
        batch::apply(&mut sdk, &inputs),
        Err(BatchError::Insufficient {
            requested: 1364,
            maximum: 1363
        })
    ));
    assert_eq!(remaining_crossings(&sdk), 4089);
    assert_eq!(events.borrow().len(), 4);
    let Ok(values) = batch::apply(&mut sdk, &inputs[..1363]) else {
        panic!("exact-fit batch refused");
    };
    assert!(values.into_iter().eq((1..=1363).map(|v| v * 2 + 2)));
    assert_eq!(remaining_crossings(&sdk), 0);
    assert!(events.borrow()[4..]
        .iter()
        .copied()
        .eq((1..=1363).flat_map(|v| [("double", v), ("adjust", v * 2)])));

    events.borrow_mut().clear();
    let mut sdk = NativeRustSdk::new(callbacks(), &["host.math"])?;
    let mut output = [-1; 1364];
    let items = [input(20), input(0), input(7)];
    assert!(matches!(
        batch_into::apply(&mut sdk, &items, &mut output),
        Err(batch_into::BatchError::Call {
            completed: 1,
            error: NativeRustSdkCallError::HostFailed,
        })
    ));
    assert_eq!(output[0], 42);
    assert!(output[1..].iter().all(|&value| value == -1));
    assert_eq!(
        &*events.borrow(),
        &[("double", 20), ("adjust", 40), ("double", 0)]
    );
    assert_eq!(remaining_crossings(&sdk), 4091);

    // Both checks would refuse the batch. The output length takes priority.
    let before = output;
    assert!(matches!(
        batch_into::apply(&mut sdk, &inputs, &mut output[..1363]),
        Err(batch_into::BatchError::OutputTooShort {
            requested: 1364,
            available: 1363,
        })
    ));
    assert_eq!(output, before);
    assert!(matches!(
        batch_into::apply(&mut sdk, &inputs, &mut output),
        Err(batch_into::BatchError::Insufficient {
            requested: 1364,
            maximum: 1363,
        })
    ));
    assert_eq!(output, before);
    assert_eq!(remaining_crossings(&sdk), 4091);
    assert_eq!(events.borrow().len(), 3);

    batch_into::apply(&mut sdk, &inputs[..1363], &mut output).unwrap();
    assert!(output[..1363]
        .iter()
        .copied()
        .eq((1..=1363).map(|v| v * 2 + 2)));
    assert_eq!(output[1363], -1);
    let before = output;
    batch_into::apply(&mut sdk, &[], &mut output).unwrap();
    assert_eq!(output, before);
    assert_eq!(remaining_crossings(&sdk), 2);
    assert_eq!(events.borrow().len(), 3 + 2 * 1363);
    Ok(())
}

fn shared_methods() -> Result<(), Error> {
    let mut host = Host::default();
    let methods = Functions {
        double: Host::double,
        adjust: Host::adjust,
    };
    assert!(matches!(
        NativeRustSdk::new(methods.with_state(&mut host), &[]),
        Err(NativeRustSdkAdmissionError)
    ));
    assert_eq!(host.count, 0);
    {
        let methods = Functions {
            double: Host::double,
            adjust: Host::adjust,
        };
        exercise_methods(NativeRustSdk::new(
            methods.with_state(&mut host),
            &["host.math"],
        )?)?;
    }
    check_order(&host);
    {
        let methods = Functions {
            double: Host::double,
            adjust: Host::adjust,
        };
        let mut sdk = NativeRustSdk::new(methods.with_state(&mut host), &["host.math"])?;
        assert_eq!(sdk.apply(5)?, 12);
    }
    check_reuse(&host);
    Ok(())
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
    shared_methods()?;
    named_host()?;
    crossing_budget()?;
    preflight_exact_fit()?;
    batch_calls()?;
    shared_callbacks()?;
    named_callback_arguments()?;
    std::io::stdout().lock().write_all(b"42\n")?;
    Ok(())
}
