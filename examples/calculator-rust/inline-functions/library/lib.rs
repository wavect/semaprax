#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    pub mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure infallible bind crate::double;
    private fn add_two(value: i64) -> i64 { value + 2 }
    fn apply(value: i64) -> i64 uses { host.math } {
        add_two(twice(value))
    }
}

fn double(value: i64) -> i64 {
    value.saturating_mul(2)
}
