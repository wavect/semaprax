#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn checked(value: i64, count: i64) -> i64 { (value + 1) << count }
    fn right(value: i64, count: i64) -> i64 { value >> count }
    fn logical(value: i64, count: i64) -> i64 { i64_ushr(value, count) }
}

fn main() -> Result<(), math::Error> {
    for count in [-1, 64] {
        assert!(
            matches!(math::checked(0, count), Err(math::Error::Call(math::CallError::Semantic { code, .. })) if code.get() == 7)
        );
        assert!(
            matches!(math::right(-1, count), Err(math::Error::Call(math::CallError::Semantic { code, .. })) if code.get() == 7)
        );
        assert!(
            matches!(math::logical(-1, count), Err(math::Error::Call(math::CallError::Semantic { code, .. })) if code.get() == 7)
        );
    }
    // The value expression fails before the invalid shift count is checked.
    assert!(
        matches!(math::checked(i64::MAX, 64), Err(math::Error::Call(math::CallError::Semantic { code, .. })) if code.get() == 2)
    );
    println!("{}", math::checked(20, 1)?);
    Ok(())
}
