#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn divide(a: i64, b: i64) -> i64
        requires (b != 0)
        ensures (result > 0)
    {
        a / b
    }
}

fn assert_contract_failure(error: math::Error, expected_code: u32) {
    assert!(matches!(
        error,
        math::Error::Call(math::CallError::Semantic {
            domain_id: "semaprax.native-rust-semantics.v1",
            class: math::StatusClass::Contract,
            code,
            retryable: false,
        }) if code.get() == expected_code
    ));
}

fn main() -> Result<(), math::Error> {
    assert_contract_failure(
        math::divide(84, 0).expect_err("precondition must precede division"),
        1,
    );
    // Deliberately violate the postcondition with a valid, nonzero divisor.
    assert_contract_failure(
        math::divide(-84, 2).expect_err("negative result must not escape"),
        2,
    );
    println!("{}", math::divide(84, 2)?);
    Ok(())
}
