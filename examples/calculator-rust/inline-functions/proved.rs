#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    private fn status_value(code: i64) -> i64
        ensures (result == if code == 200 || code == 201 || code == 204 { 42 } else { 0 })
    {
        match code { 200 => 42, 201 => 42, 204 => 42, _ => 0, }
    }
    fn apply(code: i64) -> i64
        ensures (result == if code == 200 || code == 201 || code == 204 { 42 } else { 0 })
    {
        status_value(code)
    }
}

fn main() -> Result<(), math::Error> {
    for code in [200, 201, 204] {
        assert_eq!(math::apply(code)?, 42);
    }
    for code in [i64::MIN, 0, 199, 202, 205, i64::MAX] {
        assert_eq!(math::apply(code)?, 0);
    }
    println!("{}", math::apply(200)?);
    Ok(())
}
