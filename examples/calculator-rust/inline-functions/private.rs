#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    private fn double(x: i64) -> i64 { x + x }
    fn apply(x: i64) -> i64 { double(x) + 2 }
}

fn main() -> Result<(), math::Error> {
    let answer = math::apply(20)?;
    println!("{answer}");
    Ok(())
}
