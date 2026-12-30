#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn magnitude(x: i64) -> i64 { x.abs() }
    fn eager(x: i64, y: i64) -> i64 { x.abs().min(y + 1) }
    fn literal() -> i64 { (-9223372036854775808).abs() }
    fn lazy(x: i64, enabled: bool) -> i64 { if enabled { x.abs() } else { 42 } }
}

fn main() -> Result<(), math::Error> {
    for (outcome, expected) in [
        (math::magnitude(i64::MIN), 1),
        (math::literal(), 1),
        (math::eager(i64::MIN, i64::MAX), 1),
        (math::eager(0, i64::MAX), 2),
        (math::lazy(i64::MIN, true), 1),
    ] {
        assert!(matches!(outcome,
            Err(math::Error::Call(math::CallError::Semantic { code, .. })) if code.get() == expected
        ));
    }
    assert_eq!(math::magnitude(-42)?, 42);
    println!("{}", math::lazy(i64::MIN, false)?);
    Ok(())
}
