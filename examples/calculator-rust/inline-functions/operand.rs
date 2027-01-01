#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn score(code: i64, enabled: bool) -> i64
        ensures (result == (if enabled && ((code >= 200 && code < 300) || code == 304) { 42 } else { 2 }))
    {
        2 + (match code { 200..=299 | 304 if enabled => 40, _ => 0 })
    }
}

fn main() -> Result<(), math::Error> {
    for (code, expected) in [
        (i64::MIN, 2),
        (199, 2),
        (200, 42),
        (299, 42),
        (300, 2),
        (304, 42),
        (305, 2),
        (i64::MAX, 2),
    ] {
        assert_eq!(math::score(code, true)?, expected);
        assert_eq!(math::score(code, false)?, 2);
    }
    println!("{}", math::score(299, true)?);
    Ok(())
}
