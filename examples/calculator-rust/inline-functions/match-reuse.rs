#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn priority_score(code: i64) -> i64
        ensures (result == if (code & 3) == 0 { 0 } else if (code & 3) == 1 { 14 } else if (code & 3) == 2 { 28 } else { 42 })
    {
        let weight = match code & 3 { 0 => 0, 1 => 7, 2 => 14, _ => 21, };
        weight + weight
    }
}

fn main() -> Result<(), math::Error> {
    for (code, expected) in [
        (i64::MIN, 0),
        (0, 0),
        (1, 14),
        (2, 28),
        (3, 42),
        (4, 0),
        (-1, 42),
        (i64::MAX, 42),
    ] {
        assert_eq!(math::priority_score(code)?, expected);
    }
    println!("{}", math::priority_score(3)?);
    Ok(())
}
