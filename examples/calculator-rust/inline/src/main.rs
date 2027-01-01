include!(concat!(env!("OUT_DIR"), "/semaprax_inline.rs"));

semaprax! {
    mod math;
    exports ["math.apply"];
    imports ["host.double"];
    capabilities ["host.math"];
    source r#"module calculator.inline_math;

permit { host.math }

@id("host.math")
interface HostMath
    permits { host.math }
{
    @id("host.double")
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure infallible;
}

@id("math.apply")
fn apply(value: i64) -> i64
    uses { host.math }
{
    twice(value) + 2
}

@id("math.main")
fn main() -> i64
{
    0
}
"#;
}

fn twice(value: i64) -> i64 {
    value.checked_mul(2).expect("host doubling overflow")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let host = || math::Functions { double: twice };
    assert!(matches!(
        math::NativeRustSdk::new(host(), &[]),
        Err(math::NativeRustSdkAdmissionError)
    ));
    let mut sdk = math::NativeRustSdk::new(host(), &["host.math"])?;

    // Doubling fits, but the addition in SEMAPRAX overflows.
    assert!(matches!(
        sdk.apply(i64::MAX / 2),
        Err(math::NativeRustSdkCallError::Semantic {
            class: math::NativeRustSdkStatusClass::Semantic,
            code,
            ..
        }) if code.get() == 2
    ));
    println!("{}", sdk.apply(20)?);
    Ok(())
}
