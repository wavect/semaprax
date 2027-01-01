use core::num::NonZeroU32;
use std::io::Write as _;

use semaprax_generated_native_rust_sdk::{
    batch, batch_into, checked_callback, exports, named, preflight, remaining_crossings,
    NativeRustSdk, NativeRustSdkCallError, NativeRustSdkImports, NativeRustSdkStatusClass,
};

const OUTPUT: &[u8] = b"42\n";

struct Host;

impl NativeRustSdkImports for Host {}

fn main() -> Result<(), exports::Error> {
    assert_eq!(exports::add(19, 23)?, 42);
    let inverted = [false, true]
        .into_iter()
        .map(exports::not)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(inverted, [true, false]);

    let failure = exports::divide(1, 0).expect_err("division requires a nonzero divisor");
    let status = NativeRustSdkCallError::Semantic {
        domain_id: "semaprax.native-rust-semantics.v1",
        code: NonZeroU32::MIN,
        class: NativeRustSdkStatusClass::Contract,
        retryable: false,
    };
    assert_eq!(failure.to_string(), status.to_string());
    assert_eq!(
        std::error::Error::source(&failure)
            .and_then(|error| error.downcast_ref::<NativeRustSdkCallError>()),
        Some(&status)
    );
    let mut sdk = NativeRustSdk::new(Host, &[]).expect("admit named calculator calls");
    assert!(matches!(
        named::divide { right: 0, left: 84 }.call(&mut sdk),
        Err(preflight::PreflightError::Call(error)) if error == status
    ));
    assert_eq!(named::divide { right: 2, left: 84 }.call(&mut sdk), Ok(42));

    let negative = checked_callback::spx_calculator_dot_is_hyphen_negative(&mut sdk);
    let signs = [-1, 0]
        .into_iter()
        .map(negative)
        .collect::<Result<Vec<_>, _>>();
    assert_eq!(signs, Ok(vec![true, false]));
    assert_eq!(remaining_crossings(&sdk), 4092);

    let mut divisions = [
        named::divide { right: 2, left: 84 },
        named::divide { right: 3, left: 27 },
        named::divide { right: 5, left: 20 },
    ];
    assert!(matches!(batch::divide(&mut sdk, &divisions), Ok(values) if values == [42, 9, 4]));
    divisions[1].right = 0;
    let before = remaining_crossings(&sdk);
    assert!(matches!(
        batch::divide(&mut sdk, &divisions),
        Err(batch::BatchError::Call { completed, error }) if completed == [42] && error == status
    ));
    assert_eq!(remaining_crossings(&sdk), before - 2);
    assert!(matches!(batch::divide(&mut sdk, &divisions[2..]), Ok(values) if values == [4]));

    let mut output = [-1, -2, -3, -4];
    let before = remaining_crossings(&sdk);
    assert!(matches!(
        batch_into::divide(&mut sdk, &divisions, &mut output),
        Err(batch_into::BatchError::Call { completed: 1, error }) if error == status
    ));
    assert_eq!(output, [42, -2, -3, -4]);
    assert_eq!(remaining_crossings(&sdk), before - 2);
    divisions[1].right = 3;
    batch_into::divide(&mut sdk, &divisions, &mut output).unwrap();
    assert_eq!(output, [42, 9, 4, -4]);
    assert_eq!(remaining_crossings(&sdk), before - 5);

    let maximum = remaining_crossings(&sdk);
    let items = (0..=maximum)
        .map(|_| named::divide { right: 2, left: 84 })
        .collect::<Vec<_>>();
    let mut results = vec![-1; items.len()];
    assert!(matches!(
        batch_into::divide(&mut sdk, &items, &mut results[..1]),
        Err(batch_into::BatchError::OutputTooShort { requested, available: 1 })
            if requested == items.len()
    ));
    assert!(matches!(
        batch_into::divide(&mut sdk, &items, &mut results),
        Err(batch_into::BatchError::Insufficient { requested, maximum: limit })
            if requested == items.len() && limit == maximum
    ));
    assert!(results.iter().all(|&value| value == -1));
    assert_eq!(remaining_crossings(&sdk), maximum);
    batch_into::divide(&mut sdk, &items[..maximum as usize], &mut results).unwrap();
    assert_eq!(remaining_crossings(&sdk), 0);
    batch_into::divide(&mut sdk, &[], &mut results).unwrap();
    assert!(results[..maximum as usize].iter().all(|&value| value == 42));
    assert_eq!(results[maximum as usize], -1);

    assert_eq!(failure, exports::Error::Call(status));
    assert_eq!(exports::divide(84, 2)?, 42);

    assert!(NativeRustSdk::new(Host, &["unexpected.capability"]).is_err());
    let mut calculator = NativeRustSdk::new(Host, &[]).expect("admit generated calculator SDK");
    assert_eq!(remaining_crossings(&calculator), 4096);
    assert_eq!(calculator.spx_calculator_dot_add(19, 23), Ok(42));
    assert_eq!(calculator.spx_calculator_dot_subtract(23, 19), Ok(4));
    assert_eq!(calculator.spx_calculator_dot_multiply(6, 7), Ok(42));
    assert_eq!(calculator.spx_calculator_dot_divide(84, 2), Ok(42));
    assert_eq!(remaining_crossings(&calculator), 4092);
    assert_eq!(
        calculator.spx_calculator_dot_divide(1, 0),
        Err(NativeRustSdkCallError::Semantic {
            domain_id: "semaprax.native-rust-semantics.v1",
            code: NonZeroU32::new(1).unwrap(),
            class: NativeRustSdkStatusClass::Contract,
            retryable: false,
        })
    );
    assert_eq!(remaining_crossings(&calculator), 4091);
    assert_eq!(
        calculator.spx_calculator_dot_is_hyphen_negative(-1),
        Ok(true)
    );
    assert_eq!(calculator.spx_calculator_dot_not(true), Ok(false));
    assert!(matches!(preflight::add(&mut calculator, 19, 23), Ok(42)));
    assert!(matches!(
        preflight::spx_calculator_dot_divide(&mut calculator, 84, 2),
        Ok(42)
    ));
    assert_eq!(remaining_crossings(&calculator), 4087);
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(OUTPUT).unwrap();
    stdout.flush().unwrap();
    Ok(())
}
