// Compile this unchanged first, then select exactly one invalid host below.
use semaprax_generated_native_rust_sdk::{bind_host, NativeRustSdk, RustHost};

struct Host;

impl RustHost for Host {
    fn double(&mut self, value: i64) -> i64 {
        value.saturating_mul(2)
    }

    #[cfg(not(any(missing_method, wrong_result)))]
    fn adjust(
        &mut self,
        value: i64,
    ) -> Result<i64, semaprax_generated_native_rust_sdk::ImportError> {
        Ok(value)
    }

    #[cfg(wrong_result)]
    fn adjust(&mut self, value: i64) -> i64 {
        value
    }
}

fn main() {
    let mut host = Host;
    let mut sdk = NativeRustSdk::new(bind_host(&mut host), &["host.math"]).unwrap();
    #[cfg(overlap)]
    let _second = bind_host(&mut host);
    assert_eq!(sdk.apply(21), Ok(42));
}
