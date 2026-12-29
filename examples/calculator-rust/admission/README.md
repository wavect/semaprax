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

## Checking capacity for a batch

When the calls depend on callbacks, use the [generated batch function](../README.md#batch-calls)
to check capacity before the first host effect. The [paired caller](batch.rs)
compares a loop that knows this particular export costs at most three crossings
with `batch::apply(sdk, calls)`. Only the generated function tracks changes
to the export's verified bound. The loop is specific to this example.

With the native builder tools selected, run from the repository root.

```sh
root=$(mktemp -d "$TMPDIR/native-batch.XXXXXXXX")
examples=examples/calculator-rust
semaprax-native-rust-sdk source --stdin --output "$root/callback-sdk" \
    --export calculator.apply --import host.double --import host.adjust \
    --capability host.math <"$examples/functions/math.spx"
mkdir -p "$root/callback-consumer/src"
cp "$examples/callback-consumer/Cargo.toml" "$root/callback-consumer/"
cp "$examples/admission/batch.rs" "$root/callback-consumer/src/main.rs"
(cd "$root/callback-consumer" && cargo generate-lockfile --offline &&
    CARGO_TARGET_DIR="$root/target" cargo run --locked --offline --jobs 1)
```

At `d46f5c188`, both callers refused 1,366 inputs without a callback,
returned `[6, 42]` in order, then reported `HostFailed` with prefix `[16]`.
Each finished with seven callbacks and 4,085 crossings left. In a separate
[exact-fit case](../functions/main.rs) the SDK had 4,089 crossings left.
It refused 1,364 calls, then completed 1,363 on the same bridge.

| Local macOS comparison | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Handwritten loop body | 487 | 109 | 109 |
| Generated call site | 29 | 9 | 9 |
| Mixed SDK facade before batches | 11,589 | 3,401 | 3,507 |
| Mixed SDK facade with batches | 13,365 | 3,890 | 3,996 |
| Six-export calculator facade before batches | 16,641 | 4,763 | 4,931 |
| Six-export calculator facade with batches | 19,037 | 5,436 | 5,602 |

Counts use tiktoken 0.12.0 `encode_ordinary` on UTF-8. For each caller
count the lines inside the function braces in `batch.rs`, including
indentation and the last newline. Both use the same arguments and error
type. The facade counts include all of the generated `src/lib.rs`.
Removing the appended batch module and its doc comment reproduced the
earlier mixed facade at `b63aaa4f3` and both six-export calculator
facades at `b0c3b8448` byte for byte. The focused builder used compiler
library `53471376b`. This comparison measures code size only.

## Reusing storage between batches

The same [paired caller](batch.rs) runs ten pairs of 64 inputs through
the mixed callback SDK. Each pair calls `batch::apply` and
`batch_into::apply` with the same inputs and checks every result against
`2 * value + 2`. Input values change between pairs. The run at
`3ff498079` consumed 3,840 of the SDK's 4,096 crossings.

The ten returned vectors each held 512 bytes of results, for 5,120
bytes across all ten batches. The slice path reused one 512-byte array
for all ten batches. Both paths wrote the same number of values.
These counts use `size_of_val` on initialized results. They exclude
allocator overhead, callback memory and SDK internals. They measure
neither peak memory nor elapsed time.

| Generated Rust facade | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Mixed callbacks, vector only | 13,365 | 3,890 | 3,996 |
| Mixed callbacks, both APIs | 15,230 | 4,396 | 4,501 |
| Calculator, vector only | 19,037 | 5,436 | 5,602 |
| Calculator, both APIs | 20,902 | 5,942 | 6,107 |

The table compares complete generated `src/lib.rs` files at `94641e66d`
and `ea145e23c` using tiktoken 0.12.0 `encode_ordinary`. The six-export
source and Project calculators had matching counts. The descriptor,
inner Rust and FFI files were byte-identical across versions for each
of the three SDKs. Both local builders used compiler library `53471376b`.

## Checking each iterator call

Use [checked_callback](../README.md#check-capacity-for-each-iterator-item)
when Rust supplies inputs one by one. The [mixed consumer](../functions/main.rs)
binds the closure with five crossings left. The first call uses three and
runs both host functions. The second reports two remaining and runs neither.
The same SDK then demonstrates that ordinary dispatch with those two
crossings can run the first host function before failing.

From the repository root, configure the [native SDK tool paths](../README.md#configure-macos-builds)
and set `SEMAPRAX_SDK` to the absolute path of `semaprax-native-rust-sdk`.
Use a fresh scratch directory on the build volume.

```sh
work=$(mktemp -d "$TMPDIR/checked-callback.XXXXXXXX")
bash scripts/opt3466.sh "$SEMAPRAX_SDK" "$work/limits"
bash scripts/opt3504.sh "$work/limits/target/debug/deps" "$work/probes"
```

The first probe exercises zero arguments, parameters named `sdk` and
`None`, an inconclusive estimate and a 4,096-crossing call. The second
reuses that SDK for a valid borrow and checks for E0499 on overlapping
mutable borrows and E0271 when an infallible callback is required.

| Generated Rust facade | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Mixed callbacks at `ea145e23c` | 15,230 | 4,396 | 4,501 |
| Mixed callbacks at `e5ee6329e` | 15,814 | 4,589 | 4,693 |
| Six exports at `ea145e23c` | 20,902 | 5,942 | 6,107 |
| Six exports at `e5ee6329e` | 19,675 | 5,634 | 5,792 |

The generator now emits the typed export list once for named calls,
checked callbacks and the two batch APIs. Sharing saves space across
six exports. The new closure costs more than it saves for one export.
The counts cover complete `src/lib.rs` files using tiktoken 0.12.0
`encode_ordinary`. The source and Project calculators had matching
counts. For all three SDKs the descriptor, inner Rust and FFI files
were byte-identical to their archived counterparts. The local macOS
builders linked compiler libraries from `53471376b` and `3372a43f3`
respectively. These measurements cover generated source only.

## Sharing status conversions

Each generated facade now translates an export failure in one private
method. A second private method translates host results when the SDK
has imports. In the [mixed example](../functions/main.rs) the declared
import preserves its domain, code, class and retry flag. A callback that
supplies a different class gets an adapter rejection. An infallible
import cannot supply a status, even one in the Import class.

These local macOS measurements compare complete generated `src/lib.rs`
files at `e5ee6329e` and `87bc66812`. Both builders linked the compiler
library built at `3372a43f3`. Both include checked callbacks.

| SDK and measurement | Bytes before → after | o200k_base before → after | cl100k_base before → after |
| --- | ---: | ---: | ---: |
| [One export, two imports](status-conversions/mixed.json) | 15,814 → 14,898 | 4,589 → 4,386 | 4,693 → 4,453 |
| [Six source exports](status-conversions/source.json) | 19,675 → 16,148 | 5,634 → 4,776 | 5,792 → 4,846 |
| [Six Project exports](status-conversions/project.json) | 19,675 → 16,148 | 5,634 → 4,776 | 5,792 → 4,846 |

On the mixed example, sharing saved 203 o200k_base tokens. This offsets
the 193 added by [checked callbacks](#checking-each-iterator-call).
The six-export SDKs saved 858 tokens each. Runtime speed and compiled
binary size were outside this comparison.

To compare two SDK directories generated from the same input on the
same target, run this from the repository root with tiktoken 0.12.0
and both tokenizer assets already cached locally.

```sh
python3 -B scripts/compare_native_sdk_facades.py "$BEFORE_SDK" "$AFTER_SDK"
```

The [comparison script](../../../scripts/compare_native_sdk_facades.py)
checks all eight payloads against each build's manifest. It requires the
same contract and matching hashes for the seven other files, including
the native archive, descriptor, inner Rust and FFI. It refuses to compare
the mixed and six-export SDKs with one another. Use trusted local build
directories. The tool measures source and does not authenticate a publisher.
