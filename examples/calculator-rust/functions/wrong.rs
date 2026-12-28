// Compile-negative control. The status import cannot silently drop its error channel.
use semaprax_generated_native_rust_sdk::{Functions, NativeRustSdkImports};

fn double(value: i64) -> i64 {
    value * 2
}

fn adjust(value: i64) -> i64 {
    value + 2
}

fn require_host(_: impl NativeRustSdkImports) {}

fn main() {
    require_host(Functions { double, adjust });
}
