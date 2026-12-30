#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn level(sample: i64) -> i64
        ensures (result == sample.max(-42).abs().min(42))
    {
        sample.min(42).max(-42).abs()
    }
    fn bound(value: i64, low: i64, high: i64) -> i64
        requires (low <= high)
        ensures (result == if value < low { low } else if value > high { high } else { value })
    {
        value.max(low).min(high)
    }
}

fn main() -> Result<(), math::Error> {
    for x in [i64::MIN, -43, -42, -41, -1, 0, 1, 41, 42, 43, i64::MAX] {
        assert_eq!(math::level(x)?, x.clamp(-42, 42).abs());
        assert_eq!(math::bound(x, -10, 4)?, x.clamp(-10, 4));
        assert_eq!(math::bound(x, i64::MIN, i64::MAX)?, x);
        assert_eq!(math::bound(x, -7, -7)?, -7);
    }
    println!("{}", math::level(i64::MIN)?);
    Ok(())
}
