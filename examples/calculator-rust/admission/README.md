# When to keep a native Rust SDK

Use an ordinary `exports::add` for one operation. For a known batch with the
same host and permissions, admit one SDK and keep it for the batch.

```rust
use semaprax_generated_native_rust_sdk::{Functions, NativeRustSdk};

let mut sdk = NativeRustSdk::new(Functions {}, &[])?;
for value in 1..=1024 {
    assert_eq!(sdk.add(value, 2)?, value + 2);
}
```

For a borrowed host, the equivalent constructor is
`NativeRustSdk::new(bind_host(&mut host), &["host.math"])?`. Keep the SDK on
its creating thread. Its borrow lasts until the SDK is dropped or no longer
used. The [bridge limit](../../../docs/NATIVE-RUST-INTEROP-V1.md#abi-and-status)
is **4,096 crossings per instance**. An export consumes one crossing.
Each Rust callback consumes another. The calculator's successful
`apply` calls `double` and `adjust`, costing three total. A failed operation
may already have run a callback. Never retry a rejected write automatically.

## Local paired measurements

The [raw results](local-macos.csv) use the probe in `362d18415` and a
native builder compiled at `712303d19` on an Apple M3 Pro with rustc
1.98.0, Apple Clang 21 and macOS arm64. The SDK builder was a debug binary.
Each consumer used Cargo release settings and the same generated package
for both variants. Each number is the median of eight samples in nanoseconds
per completed call.

| Operation | Admit every call | Admit once per 1,024 calls |
| --- | ---: | ---: |
| Rust calls SEMAPRAX addition | 9.18 | 5.21 |
| Rust calls SEMAPRAX and receives two Rust callbacks | 17.03 | 13.89 |

From the repository root, [select the native tools](../README.md#configure-macos-builds),
then run with an installed builder.

```sh
SEMAPRAX_NATIVE_RUST_SDK=/absolute/path/to/semaprax-native-rust-sdk \
  examples/calculator-rust/admission/run.sh > samples.csv
```

The script generates both SDKs in a new temporary directory and builds
the two small consumers serially with offline lockfiles. The only dependency
of each consumer is its generated SDK. The first run of each path warms it
up. The [driver](measure.rs) then alternates which path runs first. Each
sample totals 128 timed batches of 1,024 calls. Timings include admission,
calls, per-result checks, checksum accumulation and SDK destruction. They
exclude builds, startup, host construction, failure controls and final
assertions. CSV times are totals in nanoseconds. Individual samples drifted
during the run. Both retained paths were faster within each pair on this
machine. The figures describe only these two programs.

[Addition](exports.rs) checks an unexpected capability and a division
contract failure followed by successful division. The [round trip](roundtrip.rs)
checks missing and extra capabilities, an exact import error, recovery and
both callback counts. Both consumers check every result and an independent
sum. A preliminary 250,000-call loop on one SDK hit `AdapterRejected`.
The measured batches stay within the existing limit and never retry.
