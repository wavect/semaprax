#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn checked(x: i64, y: i64) -> i64 { (x + 1) & (10 / y) }
    fn combine(x: i64, y: i64) -> i64 {
        let mask = 255;
        (x | y) ^ y & mask
    }
}

fn main() -> Result<(), math::Error> {
    for (x, y) in [(-1, 257), (i64::MIN, -1), (42, 0), (i64::MAX, 127)] {
        assert_eq!(math::combine(x, y)?, (x | y) ^ (y & 255));
    }
    assert_eq!(math::checked(3, 2)?, 4);
    // Both operands would fail. Only the left error may escape.
    assert!(matches!(
        math::checked(i64::MAX, 0),
        Err(math::Error::Call(math::CallError::Semantic { code, .. })) if code.get() == 2
    ));
    assert!(matches!(
        math::checked(0, 0),
        Err(math::Error::Call(math::CallError::Semantic { code, .. })) if code.get() == 5
    ));
    println!("{}", math::combine(42, 0)?);
    Ok(())
}
