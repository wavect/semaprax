#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn classify(code: i64, enabled: bool) -> i64
        ensures (result == if code >= 100 && code < 200 { 10 } else if enabled && ((code >= 200 && code < 300) || (code >= 304 && code <= 305)) { 42 } else { 0 })
    {
        match code {
            100..200 => 10,
            200..300 | 304..=305 if enabled => 42,
            _ => 0,
        }
    }
}

fn main() -> Result<(), math::Error> {
    for (code, enabled, expected) in [
        (i64::MIN, true, 0),
        (99, true, 0),
        (100, false, 10),
        (199, true, 10),
        (200, true, 42),
        (299, true, 42),
        (300, true, 0),
        (303, true, 0),
        (304, true, 42),
        (305, true, 42),
        (306, true, 0),
        (200, false, 0),
        (304, false, 0),
        (i64::MAX, true, 0),
    ] {
        assert_eq!(math::classify(code, enabled)?, expected);
    }
    println!("{}", math::classify(200, true)?);
    Ok(())
}
