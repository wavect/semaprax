#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn classify(code: i64, enabled: bool) -> i64
        ensures (result == if enabled && code <= 0 { 1 } else if code < -10 { -1 } else if code >= 100 { 42 } else { 0 })
    {
        match code {
            ..=0 if enabled => 1,
            ..-10 => -1,
            100.. => 42,
            _ => 0,
        }
    }
}

fn main() -> Result<(), math::Error> {
    for (code, enabled, expected) in [
        (i64::MIN, false, -1),
        (i64::MIN, true, 1),
        (-11, false, -1),
        (-10, false, 0),
        (-1, true, 1),
        (0, true, 1),
        (0, false, 0),
        (1, true, 0),
        (99, false, 0),
        (100, false, 42),
        (i64::MAX, true, 42),
    ] {
        assert_eq!(math::classify(code, enabled)?, expected);
    }
    println!("{}", math::classify(100, false)?);
    Ok(())
}
