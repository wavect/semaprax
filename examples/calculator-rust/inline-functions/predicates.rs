#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn category(x: i64, enabled: bool) -> i64
        requires (match x { ..0 => enabled, _ => true })
        ensures (match x { ..0 => result == -1, 0..=9 if enabled => result == 42, _ => result == 0 })
    {
        if x < 0 { -1 } else if enabled && x < 10 { 42 } else { 0 }
    }
}

fn main() -> Result<(), math::Error> {
    for (x, enabled, expected) in [
        (i64::MIN, true, -1),
        (-1, true, -1),
        (0, false, 0),
        (0, true, 42),
        (9, false, 0),
        (9, true, 42),
        (10, false, 0),
        (10, true, 0),
        (i64::MAX, false, 0),
        (i64::MAX, true, 0),
    ] {
        assert_eq!(math::category(x, enabled)?, expected);
    }
    for x in [i64::MIN, -1] {
        assert!(matches!(
            math::category(x, false),
            Err(math::Error::Call(math::CallError::Semantic {
                domain_id: "semaprax.native-rust-semantics.v1",
                class: math::StatusClass::Contract,
                code,
                retryable: false,
            })) if code.get() == 1
        ));
        assert_eq!(math::category(0, true)?, 42);
    }
    println!("{}", math::category(9, true)?);
    Ok(())
}
