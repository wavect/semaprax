#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn add(a: i64, b: i64) -> i64 { a + b }
    fn positive(n: i64) -> bool { n > 0 }
}

fn main() -> Result<(), math::Error> {
    assert!(!math::positive(0)?);
    assert!(matches!(
        math::add(i64::MAX, 1),
        Err(math::Error::Call(math::CallError::Semantic {
            class: math::StatusClass::Semantic,
            code,
            ..
        })) if code.get() == 2
    ));
    let answer = math::add(19, 23)?;
    assert!(math::positive(answer)?);
    println!("{answer}");
    Ok(())
}
