// An immutable method cannot implement the required mutable receiver signature.
use semaprax_generated_native_rust_sdk::{Functions, ImportError, NativeRustSdkImports};

struct Host;

impl Host {
    fn double(&self, value: i64) -> i64 {
        value
    }
    fn adjust(&mut self, value: i64) -> Result<i64, ImportError> {
        Ok(value)
    }
}

fn require_host(_: impl NativeRustSdkImports) {}

fn main() {
    let mut host = Host;
    require_host(
        Functions {
            double: Host::double,
            adjust: Host::adjust,
        }
        .with_state(&mut host),
    );
}
