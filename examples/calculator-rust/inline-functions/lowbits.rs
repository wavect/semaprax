#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn apply(value: i64) -> i64
        ensures (result == if (value & 3) == 0 { 10 } else if (value & 3) == 1 { 20 } else if (value & 3) == 2 { 30 } else { 42 })
    {
        match value & 3 { 0 => 10, 1 => 20, 2 => 30, _ => 42, }
    }
}

fn main() -> Result<(), math::Error> {
    for (value, expected) in [
        (i64::MIN, 10),
        (-1, 42),
        (0, 10),
        (1, 20),
        (2, 30),
        (i64::MAX, 42),
    ] {
        assert_eq!(math::apply(value)?, expected);
    }
    println!("{}", math::apply(3)?);
    Ok(())
}
