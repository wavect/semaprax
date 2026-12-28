use core::num::NonZeroU32;
use std::io::Write as _;

use semaprax_generated_native_rust_sdk::{
    exports, preflight, remaining_crossings, NativeRustSdk, NativeRustSdkCallError,
    NativeRustSdkImports, NativeRustSdkStatusClass,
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
