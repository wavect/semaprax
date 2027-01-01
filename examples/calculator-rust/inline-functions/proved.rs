#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    private fn status_value(code: i64, enabled: bool) -> i64
        ensures (result == if enabled && (code == 200 || code == 201 || code == 204) { 42 } else { 0 })
    {
        match code { 200 | 201 | 204 if enabled => 42, _ => 0, }
    }
    fn apply(code: i64, enabled: bool) -> i64
        ensures (result == if enabled && (code == 200 || code == 201 || code == 204) { 42 } else { 0 })
    {
        status_value(code, enabled)
    }
}

fn main() -> Result<(), math::Error> {
    for code in [200, 201, 204] {
        assert_eq!(math::apply(code, true)?, 42);
        assert_eq!(math::apply(code, false)?, 0);
    }
    for code in [i64::MIN, 0, 199, 202, 205, i64::MAX] {
        assert_eq!(math::apply(code, true)?, 0);
    }
    println!("{}", math::apply(200, true)?);
    Ok(())
}
