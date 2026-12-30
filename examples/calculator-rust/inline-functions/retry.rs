#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn retry(code: i64, attempt: i64, enabled: bool) -> bool
        ensures (result == (enabled && ((attempt >= 0 && attempt < 3 && (code == 408 || code == 429 || (code >= 500 && code <= 599))) || (code == 409 && attempt == 0))))
    {
        matches!((code, attempt), (408 | 429 | 500..=599, 0..3) | (409, 0) if enabled && 1 / code >= 0)
    }
}

fn main() -> Result<(), math::Error> {
    for code in [
        i64::MIN,
        -1,
        0,
        1,
        408,
        409,
        429,
        499,
        500,
        598,
        599,
        600,
        i64::MAX,
    ] {
        for attempt in [i64::MIN, -1, 0, 1, 2, 3, i64::MAX] {
            for enabled in [false, true] {
                let expected = matches!((code, attempt), (408 | 429 | 500..600, 0..3) | (409, 0) if enabled && 1 / code >= 0);
                assert_eq!(math::retry(code, attempt, enabled)?, expected);
            }
        }
    }
    println!("{}", if math::retry(500, 2, true)? { 42 } else { 0 });
    Ok(())
}
