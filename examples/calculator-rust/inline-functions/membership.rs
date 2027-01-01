#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn accepted(code: i64, enabled: bool) -> bool
        ensures (result == (enabled && ((code >= 200 && code <= 299) || code == 304)))
    {
        matches!(code, 200..=299 | 304 if enabled && 1 / code >= 0)
    }
}

fn main() -> Result<(), math::Error> {
    for (code, expected) in [
        (i64::MIN, false),
        (0, false),
        (199, false),
        (200, true),
        (299, true),
        (300, false),
        (303, false),
        (304, true),
        (305, false),
        (i64::MAX, false),
    ] {
        assert_eq!(math::accepted(code, true)?, expected);
        assert!(!math::accepted(code, false)?);
    }
    println!("{}", if math::accepted(200, true)? { 42 } else { 0 });
    Ok(())
}
