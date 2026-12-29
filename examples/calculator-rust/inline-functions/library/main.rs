#![forbid(unsafe_code)]
use semaprax_calculator_inline_functions::math;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert!(matches!(
        math::connect(&[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    let mut sdk = math::connect(&["host.math"])?;
    let answer = sdk.apply(20)?;
    assert_eq!(answer, 42);
    println!("{answer}");
    Ok(())
}
