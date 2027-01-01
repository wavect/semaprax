# Rust calculator consumer

To keep both languages in [one Rust file](inline/src/main.rs), use the
[inline Cargo helper](../../crates/semaprax-inline/README.md). It builds a
native SDK for the embedded source and checks the declaration before linking.
For a caller with `#![forbid(unsafe_code)]`, the [inline bridge example](inline-safe/src/main.rs)
keeps the FFI in a separate [Cargo dependency](../../crates/semaprax-inline/README.md#keep-unsafe-code-out-of-the-caller).

For a [pure function block](inline-functions/src/main.rs), write the function bodies
directly inside `semaprax!` and call `math::add(19, 23)?` from Rust.
The [callback block](inline-functions/callback.rs) declares `import rust fn`
beside its caller and supplies a Rust implementation at SDK admission.
Run both examples with [the bridge replay](../../scripts/opt3526.sh).

This standalone example has two phases. The setup package calls the public
SEMAPRAX Native Rust SDK builder for `../calculator.spx`. The consumer package
then depends only on the generated `semaprax-generated-native-rust-sdk` package at
`../generated-sdk`; it has no source or workspace dependency on the SEMAPRAX
compiler.

The hosted public-SDK gate copies this directory to a fresh temporary
directory, builds `generated-sdk` there, and runs the consumer with Cargo in
locked offline mode. The repository intentionally does not contain generated
SDK artifacts.

`build-script-consumer/` is the RI-10 prepared-only ordinary Cargo route. Its
build script stages one explicitly prepared SDK in `OUT_DIR` and never starts
the SEMAPRAX compiler or nested Cargo. Its own README records the clean
consumer command and the tracked-input rebuild contract.

The same gate builds `callback-sdk` from `callback.spx` and runs the separate
callback consumer. Its host implements only the stable-ID-derived callback
method and returns the generated closed import-result type.

The additive `project` setup mode accepts an authenticated Project Manifest v1
path and emits `generated-project-sdk`. The separate `project-consumer` uses
all six stable-ID exports selected by
`../calculator-project/semaprax.toml`. The Project integration gate builds and
runs this consumer before and after a daemon-applied display rename, with the
daemon shut down before the second build. The two packages intentionally bind
different Project and source revisions; the evidence compares their public
stable-ID behavior, not whole-package bytes.

## Call the calculator directly

Both generated calculator packages expose ordinary Rust functions.

```rust
use semaprax_generated_native_rust_sdk::exports;

fn example() -> Result<(), exports::Error> {
    assert_eq!(exports::add(19, 23)?, 42);
    let inverted = [false, true].into_iter().map(exports::not)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(inverted, [true, false]);
    Ok(())
}
```

Each call admits a fresh empty host. Reuse the explicit SDK for repeated
calls when admission cost matters. The [paired Rust measurements](admission/README.md)
show how to bound a batch within the 4,096 crossings per SDK, including
callbacks. The [consumer](consumer/src/main.rs)
and [Project consumer](project-consumer/src/main.rs) distinguish a division
contract failure inside `exports::Error::Call` from host admission failure
and then divide successfully. Only non-indexed scalar packages without
imports or capabilities expose these functions. Use the encoded method
for ambiguous names or tails such as `is-negative`.

## Pass arguments by name

Both operands of `divide` are `i64`. To make the divisor explicit,
construct a call by field name. The generated adapter forwards the
values in SEMAPRAX declaration order even when you write `right` first.

```rust
use semaprax_generated_native_rust_sdk::{named, NativeRustSdk, NativeRustSdkImports};

struct Host;
impl NativeRustSdkImports for Host {}

let mut sdk = NativeRustSdk::new(Host, &[]).unwrap();
assert_eq!(named::divide { right: 2, left: 84 }.call(&mut sdk), Ok(42));
```

The [source consumer](consumer/src/main.rs) and [Project consumer](project-consumer/src/main.rs)
first try zero as the divisor. They check the contract error, then
reuse the SDK for the successful call. The [callback example](functions/main.rs)
also uses `named::apply { value: 20 }.call(&mut sdk)`. When only two
crossings remain, the adapter refuses the call before either Rust
callback runs.

Named calls use [preflight](#check-capacity-before-dispatch). Use
`preview --call-plan` or `preview-project --call-plan` to see the
source names. Check the [field naming rules](../../docs/NATIVE-RUST-INTEROP-V1.md#named-arguments)
when a parameter is a Rust keyword or begins with `spx_`.

## Inspect the Project before building

From the repository root, an installed builder can show the six signatures
without configuring the native toolchain. The JSON includes the Project and
workspace revisions and the subject and descriptor digests.

```sh
semaprax-native-rust-sdk preview-project --manifest-path examples/calculator-project/semaprax.toml
semaprax-native-rust-sdk preview-project --manifest-path examples/calculator-project/semaprax.toml --json
```

Rust callers can use `preview_project_native_rust_sdk(&manifest_path)`.
For a Project with callbacks, substitute `--rust-host` for `--json` to print
a starting host whose methods all return `HostFailure`. This calculator has
no imports, so its implementation is empty. Building still checks the
current Project independently.

## Configure macOS builds

Run the following from the repository root in the shell you will use for
the SDK builds and Rust consumers. Select your installed Rust toolchain
first. For Homebrew or rustup, select the direct compiler under the
active sysroot. The `preview --stdin` command below only needs the
installed builder binary and input bytes. You can skip this setup for
preview.

```sh
sysroot="$(rustc --print sysroot)"
export RUSTC="${sysroot:?missing Rust sysroot}/bin/rustc"
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
export SDKROOT="$DEVELOPER_DIR/SDKs/MacOSX.sdk"
export CLANG="$DEVELOPER_DIR/usr/bin/clang"
export SEMAPRAX_ARCHIVER=/usr/bin/libtool
test -x "$RUSTC" && test -x "$CLANG" && test -d "$SDKROOT" && test -x "$SEMAPRAX_ARCHIVER"
```

Check that the last command succeeded before continuing. These exports
remain available to the direct `source --stdin` builds below. To build
the Project example separately, use a fresh output directory.

```sh
cargo run --locked --offline --manifest-path examples/calculator-rust/Cargo.toml -- \
  project "$(pwd)/examples/calculator-project/semaprax.toml" \
  "$(pwd)/examples/calculator-rust/generated-project-sdk"
```

Darwin requires `/usr/bin/libtool -static -D` for the archive step. Keep
the generated directory local and out of Git.

## Build the callback SDK directly from stdin

With the builder binary on `PATH` and the platform tools configured as above,
run these commands from the repository root. Set `WORK` to an existing fresh
absolute directory on the build volume. Copy the consumer package with its
relative dependency intact, then create its lockfile offline after publication.

```sh
cp -R examples/calculator-rust/callback-consumer "$WORK/callback-consumer"
semaprax-native-rust-sdk source --stdin \
  --export calculator.callback.apply --import calculator.callback.adjust \
  --output "$WORK/callback-sdk" < examples/calculator-rust/callback.spx
cargo generate-lockfile --offline --manifest-path "$WORK/callback-consumer/Cargo.toml"
cargo run --locked --offline --manifest-path "$WORK/callback-consumer/Cargo.toml"
```

The first command after the copy prints a JSON receipt for the generated
SDK. Its output directory must be absent. The example import has an empty
effect set, so no `--capability` is needed. The Rust consumer calls the
checked SEMAPRAX export, which calls the Rust host. The consumer also
checks semantic and host failures, an invalid status class and a caught
callback panic before printing `42`. Use a fresh directory to repeat the
build. The CLI uses the same [Native Rust SDK](../../docs/NATIVE-RUST-INTEROP-V1.md)
as the setup package.

## Call the SDK with a local Rust callback

The two IDs selected above end in `apply` and `adjust`. The generated
adapter accepts a plain function or a closure that borrows local state.

```rust
use semaprax_generated_native_rust_sdk::{Callbacks, NativeRustSdk, NativeRustSdkImportResult};

let mut calls = 0;
{
    let mut sdk = NativeRustSdk::new(Callbacks {
        adjust: |value: i64| {
            calls += 1;
            NativeRustSdkImportResult::Success(value + 1)
        },
    }, &[]).unwrap();
    assert_eq!(sdk.apply(19, 22), Ok(42));
}
assert_eq!(calls, 1);
```

The [consumer](callback-consumer/src/main.rs) also checks overflow before
callback dispatch, host failure and a caught panic. The SDK still requires
explicit capabilities. For duplicate or reserved ID tails, use the encoded
export method and implement `NativeRustSdkImports` as shown by `Host`.

## Pass the checked export to Rust code

Within the same SDK scope, borrow the export for a synchronous iterator.
Each call returns a `Result`. Here `try_fold` stops at the first error.

```rust
let total = {
    let mut apply = sdk.apply_callback();
    [(19, 22), (20, 20)].into_iter().try_fold(0i64, |sum, (a, b)| {
        apply(a, b).map(|value| sum + value)
    })
};
assert_eq!(total, Ok(83));
```

The consumer checks the exact error, the untouched next input, reuse of
the SDK after dropping the adapter, and host state after dropping the SDK.
If a selected ID already ends in `apply_callback`, use the original method
in a local closure such as `|a, b| sdk.apply(a, b)`.

After the locked consumer run above, keep `RUSTC` exported with the same
absolute compiler used by Cargo. From the repository root, reuse that
build for compile-only controls with a fresh scratch path and an isolated
dependency directory.

```sh
bash scripts/opt3413.sh "$WORK/callback-consumer/target/debug/deps" "$WORK/probes"
```

If Cargo used a separate target directory, pass its `debug/deps` instead.
The script requires exactly one generated SDK rlib. It checks a valid borrow
and expects E0499 for overlapping mutable uses, E0271 for losing the error
channel, E0277 for thread transfer and E0597 for escaping the SDK lifetime.
It uses Rust metadata emission and leaves the sources and diagnostics in
the scratch directory.

## Preview the selected API from Rust

In a Rust setup program depending on the local builder crate, pass the
contents of [math.spx](functions/math.spx) as `source`. The path is a
diagnostic label. This preview runs entirely in memory.

```rust
use semaprax_native_rust_interop::{preview_native_rust_sdk, NativeRustSdkOptions};
use std::path::Path;

fn inspect(source: &str) {
    let api = preview_native_rust_sdk(
        source,
        Path::new("math.spx"),
        NativeRustSdkOptions {
            exports: vec!["calculator.apply".into()],
            imports: vec!["host.double".into(), "host.adjust".into()],
            capabilities: vec!["host.math".into()],
        },
    ).unwrap();
    assert_eq!(api.capabilities, ["host.math"]);
    for export in api.exports {
        println!("{} {}", export.id, export.direct.as_ref().unwrap_or(&export.encoded));
        if let Some(callback) = export.callback {
            println!("{callback}");
        }
    }
    for import in api.imports {
        println!("{} {}", import.id, import.encoded);
        if let Some(field) = import.host {
            println!("{} {}", field.name, field.functions);
        }
    }
}
```

The `adjust` field has bound `FnMut(i64,)->Result<i64,ImportError>`.
The `double` field has bound `FnMut(i64,)->i64`. Use the original source
and selections to build a package when ready. The preview grants no
execution or publication authority.

## Use ordinary functions for mixed imports

In [math.spx](functions/math.spx), SEMAPRAX calls `adjust(twice(value))`.
The stable ID `host.double` supplies the Rust field name `double`. The
infallible function returns an `i64` directly. The `host.adjust` import
declares `failure status "host.math.v1"`, so its Rust signature returns
`Result<i64, ImportError>`. The host supplies only a nonzero code and a
retry flag. The bridge preserves the declared domain and Import class.

[main.rs](functions/main.rs) passes a plain function and a borrowing closure
through `NativeRustSdk::new(Functions { double, adjust }, &["host.math"])`.
It checks missing and extra capabilities, both retry flags, containment of
a panic in the first function, and a successful subsequent call. The second
function reports a checked addition overflow as code 18. In the stateless
SDK example it runs exactly five times across six calls.

The generated admission and call errors and the optional `ImportError`
implement `Display` and `std::error::Error`. A Rust caller can use `?`
directly with the functions above.

```rust
fn answer() -> Result<i64, Box<dyn std::error::Error + Send + Sync>> {
    let mut sdk = NativeRustSdk::new(Functions { double, adjust }, &["host.math"])?;
    Ok(sdk.apply(20)?)
}
```

Recover the typed status with `error.downcast_ref::<NativeRustSdkCallError>()`.
Semantic errors preserve the domain, class, nonzero code and retry flag.
The error text omits call arguments and panic payloads. Rust's panic hook
still runs before the bridge catches a panic. The example silences it
temporarily during the deliberate overflow and restores it before reuse.

### Inspect one callback before writing the host

```sh
source_file=examples/calculator-rust/functions/math.spx
semaprax context "$source_file" host.adjust --max-bytes 2048
```

The [callback report](../../docs/NATIVE-RUST-INTEROP-V1.md#inspect-a-manual-rust-callback)
shows that `calculator.apply` calls `host.adjust`, requires the `host.math`
grant and can receive status domain `host.math.v1`. For `host.double`
the source name is `twice` and the failure model is infallible. Use
`semaprax graph "$source_file"` for all declarations and expression trees.

At `f9e03519a` the local CLI emitted the following for this file, including
the final newline. The token counts use tiktoken 0.12.0 `encode_ordinary`
on each command's full stdout. They exclude the input and conversation.

| Request | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Full module graph | 7,109 | 1,863 | 1,803 |
| Context for `host.adjust` | 652 | 181 | 175 |

### Implement the imports on one Rust type

For a host you own, implement the generated `RustHost` trait once. In the
[mixed calculator](functions/main.rs) the ordinary Rust functions above
provide the arithmetic. Both methods update one log.

```rust
use semaprax_generated_native_rust_sdk::{bind_host, RustHost};

impl RustHost for Host {
    fn double(&mut self, value: i64) -> i64 {
        self.record("double", value);
        double(value)
    }

    fn adjust(&mut self, value: i64) -> Result<i64, ImportError> {
        self.record("adjust", value);
        adjust(value)
    }
}
```

With the host in scope the caller can now write

```rust
let mut sdk = NativeRustSdk::new(bind_host(&mut host), &["host.math"])?;
assert_eq!(sdk.apply(20)?, 42);
```

The example exercises a missing grant, an extra grant, the exact typed status
from `adjust`, a panic in `double`, recovery and a second borrow through
`&mut dyn RustHost`. The host records the same ordered calls with either
adapter. If any import lacks a unique eligible name, use
[qualified fields](#bind-two-imports-with-the-same-name) or implement
`NativeRustSdkImports` using the encoded signatures from `preview --rust-host`.

For the two methods here, the following **binding expressions only** cost
20 and 6 tokens respectively in both `o200k_base` and `cl100k_base` with
tiktoken 0.12.0. Count each line separately with `encode_ordinary`, excluding
the newline. This comparison excludes imports, method bodies, the trait
declaration and SDK construction. It measures the repeated wiring at each
call site where the application creates an SDK.

```rust
Functions { double: Host::double, adjust: Host::adjust }.with_state(&mut host)
bind_host(&mut host)
```

### Look up Rust names before building

For a `semaprax!` block, [preview the Rust file directly](../../crates/semaprax-inline/README.md#preview-the-inline-rust-api).
The helper reads the module and selections from the declaration.

Run either command from the repository root to inspect the generated
names without building an SDK.

```sh
semaprax-native-rust-sdk preview --rust-api --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  < examples/calculator-rust/functions/math.spx
semaprax-native-rust-sdk preview-project --rust-api \
  --manifest-path examples/calculator-project/semaprax.toml
```

The first command shows the mixed calculator. The target and descriptor
digest are placeholders here.

```text
Rust API calculator.functions <target> sha256:<hex>
capabilities [host.math]
export calculator.apply named::apply {value:i64} -> i64 batch::apply crossings<=3 fresh<=1365
import host.adjust Callbacks.adjust callback_args::adjust {value:i64} -> i64 failure=status(host.math.v1)
import host.double Callbacks.double callback_args::double {value:i64} -> i64 failure=infallible
```

Read the export line to find `named::apply { value: 20 }` and the
batch function. A fresh SDK has enough crossings for 1,365 such calls
at three crossings each. The import lines identify the callback that
can fail and the argument type each handler receives. The Project
command shows the [same format](../../docs/NATIVE-RUST-INTEROP-V1.md#preview-the-generated-rust-api)
for the exports and imports selected by the manifest.

For the same selections, replace `--rust-api` with `--call-plan` for JSON
or omit it for positional signatures. The table compares the cost of
reading those two outputs separately with reading the Rust API alone.
Use the separate reports when you need the original parameter names,
revision metadata or positional signatures.

| Selection | Output | Bytes | o200k_base | cl100k_base |
| --- | --- | ---: | ---: | ---: |
| Mixed | Signatures + plan | 1,557 | 484 | 483 |
| Mixed | Rust API | 444 | 133 | 133 |
| Project | Signatures + plan | 3,574 | 1,196 | 1,200 |
| Project | Rust API | 819 | 239 | 239 |

Measured with SDK builder `655352135` and compiler library `53471376b`
on `aarch64-apple-darwin`. Counts include each stdout's final newline.
Token counts use tiktoken 0.12.0 `encode_ordinary` on each output.

### Check capacity before calling Rust

From the repository root, ask the SDK builder about one call in either
direction before running the host.

```sh
semaprax-native-rust-sdk preview --call-plan --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  < examples/calculator-rust/functions/math.spx
semaprax-native-rust-sdk preview-project --call-plan \
  --manifest-path examples/calculator-project/semaprax.toml
```

The first report gives `calculator.apply` an upper bound of three. The
second maps `calculator.divide`'s two Rust arguments to `left` and
`right`, in that order. Both are `i64`. Reversing them would compile
but change the divisor. Compare the descriptor digest with the SDK
selection you plan to use. A [null bound](../../docs/NATIVE-RUST-INTEROP-V1.md#preview-argument-names-and-crossing-bounds)
means the estimate exceeds the full budget. The sum includes branches
that a particular invocation might skip.

At `1a5aec4c3`, running each command above with `--call-plan` and
then with `--json` gave matching revisions, descriptor digests, targets,
capabilities and selected IDs. Each cell below gives stdout bytes
including LF, followed by `o200k_base` and `cl100k_base` tokens from
`tiktoken` 0.12.0 `encode_ordinary`.

| Input | Signature JSON | Call plan |
| --- | ---: | ---: |
| Mixed callbacks | 1,198 / 378 / 379 | 756 / 248 / 241 |
| Calculator Project | 2,421 / 785 / 797 | 1,488 / 491 / 482 |

Use the signature report for exact Rust declarations and the call plan
for source argument order and capacity. These outputs answer different
questions. The counts measure the output an agent would need to read.

### Check capacity before dispatch

The mixed calculator calls `double` and then `adjust`. With two crossings
left, an ordinary `sdk.apply(20)` can change Rust state in `double`
before the bridge refuses `adjust`. To avoid starting in that case, use
the generated function on the same SDK.

```rust
use semaprax_generated_native_rust_sdk::preflight;

assert_eq!(preflight::apply(&mut sdk, 20)?, 42);
```

With the [example host](functions/main.rs) the success path takes
three crossings. At two, `PreflightError::Insufficient` reports both
numbers and leaves the host and budget alone. An inconclusive estimate
also stops before entry. The [bound](../../docs/NATIVE-RUST-INTEROP-V1.md#check-capacity-before-dispatch)
can include branches that never execute. Once dispatched, a failure
can still leave effects. Inspect the error before considering another call.
Use `remaining_crossings(&sdk)` for a read-only count.
The [bounded timing example](admission/README.md) shows how to plan a
batch for a known call path.

### Check capacity for each iterator item

With the mixed calculator, pass `checked_callback::apply(&mut sdk)`
directly to `map`. Collecting into a `Result` stops at the first error.

```rust
use semaprax_generated_native_rust_sdk::checked_callback;

let values = [20, 5]
    .into_iter()
    .map(checked_callback::apply(&mut sdk))
    .collect::<Result<Vec<_>, _>>()?;
assert_eq!(values, [42, 12]);
```

With five crossings left, the first call uses three. The second returns
`PreflightError::Insufficient { required: 3, remaining: 2 }` before
`double` runs for input `5`. The first call's effects remain. The ordinary
`sdk.apply_callback()` can run `double` on that second input before
`adjust` is refused. Use [batch calls](#batch-calls) when capacity must
cover all inputs before the first call.

### Batch calls

Use the SDK from the [mixed example](#preview-and-run-the-mixed-example)
to check capacity for a whole slice before any callback runs.

```rust
use semaprax_generated_native_rust_sdk::{batch, named};

let calls = [
    named::apply { value: 20 },
    named::apply { value: -1 },
    named::apply { value: 5 },
];
match batch::apply(&mut sdk, &calls) {
    Ok(values) => println!("{values:?}"),
    Err(batch::BatchError::Call { completed, error }) => {
        eprintln!("input {} failed: {error}", completed.len());
        println!("{completed:?}");
    }
    Err(batch::BatchError::Insufficient { requested, maximum }) => {
        eprintln!("requested {requested} calls, capacity covers {maximum}");
    }
    Err(batch::BatchError::Inconclusive) => eprintln!("no certified bound"),
}
```

With the example's `Functions { double, adjust }` host and sufficient
capacity, the middle input reaches `adjust` with a negative value.
`completed.len()` is the zero-based index of that failure. The last
input stays uncalled. Check host effects before deciding how to proceed.
See the [batch contract](../../docs/NATIVE-RUST-INTEROP-V1.md#batch-calls)
for the capacity calculation and empty slices.

To reuse a buffer, replace the `match` above with this call using the
same `calls` array. The fourth slot is spare.

```rust
use semaprax_generated_native_rust_sdk::batch_into;

let mut output = [-1_i64; 4];
match batch_into::apply(&mut sdk, &calls, &mut output) {
    Ok(()) => println!("{:?}", &output[..calls.len()]),
    Err(batch_into::BatchError::Call { completed, error }) => {
        eprintln!("input {completed} failed: {error}");
        println!("{:?}", &output[..completed]);
    }
    Err(_) => assert_eq!(output, [-1; 4]),
}
```

With enough capacity, the middle call fails and leaves `[42, -1, -1, -1]`.
Passing `&mut output[..2]` instead returns `OutputTooShort` before the
capacity check. Both short output and insufficient capacity leave the
buffer unchanged and run no callbacks. See
[reusing a result slice](../../docs/NATIVE-RUST-INTEROP-V1.md#reuse-a-result-slice)
for the error fields.

### Share mutable state across imports

When two Rust methods update the same value, pass the methods themselves
and borrow the receiver once. In [main.rs](functions/main.rs) the two
methods record their calls in one ordered log.

```rust
let mut host = Host::default();
{
    let methods = Functions { double: Host::double, adjust: Host::adjust };
    let mut sdk = NativeRustSdk::new(methods.with_state(&mut host), &["host.math"])?;
    assert_eq!(sdk.apply(20)?, 42);
}
assert_eq!(&host.events[..host.count], &[("double", 20), ("adjust", 40)]);
```

Each method takes `&mut self` before the arguments shown by preview.
Rust prevents conflicting access while the SDK needs the borrow. A panic
in `double` skips `adjust` and leaves the first log entry observable.
The example checks the typed failure, calls the SDK again and then lends
the same host to a second SDK.

For explicit host failures, use `Callbacks` with methods returning
`NativeRustSdkImportResult<i64>`. Both methods borrow the same log.

```rust
let mut host = Host::default();
{
    let callbacks = Callbacks {
        double: Host::callback_double,
        adjust: Host::callback_adjust,
    };
    let mut sdk = NativeRustSdk::new(callbacks.with_state(&mut host), &["host.math"])?;
    assert_eq!(sdk.apply(0), Err(NativeRustSdkCallError::HostFailed));
}
assert_eq!(&host.events[..host.count], &[("double", 0)]);
```

Here `double` returns `HostFailure` on zero, so `adjust` never runs.
For negative inputs, the example also checks that a valid import status
keeps its code, retryability and declared domain, and that an invalid
status class is rejected. The same locked consumer exercises both hosts.

### Preview and run the mixed example

Preview both directions before configuring native tools. Add `--json`
for the versioned report with source revision and descriptor digest.

```sh
semaprax-native-rust-sdk preview --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  < examples/calculator-rust/functions/math.spx
```

Build separately with the tool setup above and a fresh absolute `WORK`
directory. Reuse the independent consumer manifest and replace its entry
point.

```sh
src=examples/calculator-rust/functions
cp -R examples/calculator-rust/callback-consumer "$WORK/callback-consumer"
cp "$src/main.rs" "$WORK/callback-consumer/src/main.rs"
semaprax-native-rust-sdk source --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  --output "$WORK/callback-sdk" < "$src/math.spx"
manifest="$WORK/callback-consumer/Cargo.toml"
cargo generate-lockfile --offline --manifest-path "$manifest"
cargo run --offline --locked --manifest-path "$manifest"
```

Expect `42` and LF.

### Read callback arguments by name

The [mixed example](functions/main.rs) reads the `value` parameter
declared by both imports in [math.spx](functions/math.spx). The SDK
maps positional inputs to the checked field names before running your
closure.

```rust
use semaprax_generated_native_rust_sdk::{callback_args, Functions, NativeRustSdk};

let functions = Functions {
    double: callback_args::double::bind(|args| double(args.value)),
    adjust: callback_args::adjust::bind(|args| adjust(args.value)),
};
let mut sdk = NativeRustSdk::new(functions, &["host.math"])?;
assert_eq!(sdk.apply(20)?, 42);
```

To share an event log, the example uses `Callbacks` with
`callback_args::adjust::bind_with_state(|s: &mut Host, args| s.callback_adjust(args.value))`
and attaches the log's owner with `callbacks.with_state(&mut host)`.
A failed `double` skips `adjust`. The next call succeeds on the same SDK.
For imports with colliding names, use the
[encoded argument types](../../docs/NATIVE-RUST-INTEROP-V1.md#named-callback-arguments)
such as `callback_args::spx_left_dot_read`.

### Start with named Rust callbacks

The calculator above imports `host.double` and `host.adjust`. To implement
them with closures, ask the SDK to write the Rust types and argument list
for you. Save the preview in a fresh file in the temporary consumer.

```sh
semaprax-native-rust-sdk preview --rust-callbacks --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  < "$src/math.spx" > "$WORK/callback-consumer/src/handlers.rs"
```

Try this `src/main.rs` with the same SDK package.

```rust
mod handlers;
use semaprax_generated_native_rust_sdk::{NativeRustSdk, NativeRustSdkCallError};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut sdk = NativeRustSdk::new(handlers::callbacks(), &["host.math"])?;
    assert_eq!(sdk.apply(20), Err(NativeRustSdkCallError::HostFailed));
    Ok(())
}
```

In `handlers.rs`, replace the final expression of `double` with

```rust
arg_0.checked_mul(2).map_or(
    NativeRustSdkImportResult::HostFailure,
    NativeRustSdkImportResult::Success,
)
```

Make the same edit to `adjust` with `checked_add(2)`. Then change the
assertion to `assert_eq!(sdk.apply(20)?, 42);`. The
[executable example](../../scripts/opt3462.sh) also checks that the
same SDK can recover from overflow in either closure. For shared mutable
state, use [one borrowed host](#implement-the-imports-on-one-rust-type).

For a linked Project, use `preview-project --rust-callbacks --manifest-path
<path>`. If no callbacks are selected or a Rust field name is unavailable,
the command reports `SPX-B112`. Use the encoded method template below.

### Generate callbacks with named inputs

Use the [mixed calculator SDK](#preview-and-run-the-mixed-example) and
the `src/main.rs` from [the callback example](#start-with-named-rust-callbacks).
Start with a fresh `handlers.rs` so you keep any previous edits.

```sh
semaprax-native-rust-sdk preview --rust-named --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  < "$src/math.spx" > "$WORK/callback-consumer/src/handlers.rs"
```

The untouched module gives `HostFailed`. In `adjust`, replace the typed
placeholder `let _: i64 = args.value;` and the final `HostFailure`
expression with the checked addition below. The complete field becomes

```rust
adjust: callback_args::adjust::bind(|args| -> NativeRustSdkImportResult<i64> {
    args.value.checked_add(2).map_or(
        NativeRustSdkImportResult::HostFailure,
        NativeRustSdkImportResult::Success,
    )
}),
```

In `double`, use the same body with `checked_mul(2)`. Change the assertion
in `main.rs` to `assert_eq!(sdk.apply(20)?, 42);` and remove the unused
`NativeRustSdkCallError` import. Run `cargo run --offline --locked --manifest-path "$manifest"`.

For a linked Project with imports, use
`preview-project --rust-named --manifest-path <path>`. When short names
collide, the template uses encoded names for every callback. Keep those
names and edit the bodies.

### Generate callbacks that share state

Use `--rust-state` when more than one callback needs to update the
same Rust value. Start with a fresh `handlers.rs` in the temporary
consumer for the matching SDK.

```sh
semaprax-native-rust-sdk preview --rust-state --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  < examples/calculator-rust/functions/math.spx > "$WORK/callback-consumer/src/handlers.rs"
```

For a Project, use `preview-project --rust-state --manifest-path <path>`.
The generator chooses [qualified fields](#bind-two-imports-with-the-same-name)
automatically if a short name is unavailable. The untouched callbacks
return `HostFailure`.

In `handlers.rs`, add `pub calls: Vec<i64>` inside the generated
`State` and keep its `Default` derive. In the `double` closure replace
the fallback expression with the following code.

```rust
state.calls.push(arg_0);
arg_0.checked_mul(2).map_or(
    NativeRustSdkImportResult::HostFailure,
    NativeRustSdkImportResult::Success,
)
```

Use the same code with `checked_add(2)` for `adjust`. The consumer can
inspect the arguments after the borrow ends.

```rust
mod handlers;
use semaprax_generated_native_rust_sdk::NativeRustSdk;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = handlers::State::default();
    {
        let mut sdk = NativeRustSdk::new(handlers::callbacks(&mut state), &["host.math"])?;
        assert_eq!(sdk.apply(20)?, 42);
    }
    assert_eq!(state.calls, [20, 40]);
    Ok(())
}
```

The [executable check](../../scripts/opt3473.sh) also records which
callback ran and tests recovery after overflow in either callback.
Run it from the repository root with absolute paths to the CLI, each
matching Cargo `target/debug/deps` directory and a fresh scratch path.
Set `RUSTC` to the absolute path of the matching Rust compiler.

```sh
scripts/opt3473.sh "$SDK_CLI" "$ORDINARY_DEPS" "$QUALIFIED_DEPS" "$WORK/check-state"
```

### Bind two imports with the same name

Suppose two different Rust libraries both provide a function named
`read`. Their SEMAPRAX import IDs are `left.read` and `right.read`.
Use the method names from `preview --rust-host` as fields and borrow
one host for both callbacks.

```rust
let callbacks = QualifiedCallbacks {
    spx_left_dot_read: Host::double,
    spx_right_dot_read: Host::adjust,
};
let mut sdk = NativeRustSdk::new(callbacks.with_state(&mut host), &["host.math"])?;
assert_eq!(sdk.apply(20)?, 42);
```

[Run the example](functions/qualified.rs) with the tool setup above
and a fresh absolute `WORK` directory. Only the two import IDs change.
SEMAPRAX still calls the first library and passes its result to the second.

```sh
src=examples/calculator-rust/functions
cp -R examples/calculator-rust/callback-consumer "$WORK/callback-consumer"
cp "$src/qualified.rs" "$WORK/callback-consumer/src/main.rs"
sed -e 's/host[.]double/left.read/g' -e 's/host[.]adjust/right.read/g' "$src/math.spx" > "$WORK/math.spx"
semaprax-native-rust-sdk source --stdin --export calculator.apply \
  --import right.read --import left.read --capability host.math \
  --output "$WORK/callback-sdk" < "$WORK/math.spx"
manifest="$WORK/callback-consumer/Cargo.toml"
export CARGO_TARGET_DIR="$WORK/callback-consumer/target"
cargo generate-lockfile --offline --manifest-path "$manifest"
cargo run --offline --locked --manifest-path "$manifest"
```

Expect `42` and LF. The consumer checks denied admission, each possible
failure in the chain, call order, recovery and the same events through
a handwritten trait implementation. It also uses `QualifiedFunctions`
to return a typed import error. When a short name is unavailable,
**all** fields use the checked method spelling. See the [selection
rules](../../docs/NATIVE-RUST-INTEROP-V1.md#imports-that-share-a-name).

The table counts UTF-8 bytes and `tiktoken` 0.12.0 `encode_ordinary`
tokens. In the example, count from `struct Encoded` to just before
`fn qualified(`, then from there to just before `fn exercise(`. End
each slice with one LF. Both delegate to the same host methods.
Imports, host logic, tests and invocation are outside those slices.

| Rust source | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Handwritten adapter | 321 | 102 | 104 |
| Qualified adapter | 204 | 52 | 53 |
| Generated SDK src/lib.rs at `700a9b03a` | 6,574 | 1,784 | 1,866 |
| Generated SDK src/lib.rs at `0eeb9fa49` | 9,591 | 2,731 | 2,836 |

The caller saves 50 o200k_base tokens. Including the generated facade
in context costs more overall. The baseline uses the identical builder
from `9a7d36838`. Both builders used the same local `53471376b` compiler
library and input. The descriptor, inner Rust and FFI files matched
byte for byte.

### Start with an editable Rust host

Use the same selection to print a host module, even when two stable IDs
end in the same name. The shell saves stdout in a fresh file alongside
the consumer above.

```sh
semaprax-native-rust-sdk preview --rust-host --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  < "$src/math.spx" > "$WORK/callback-consumer/src/host.rs"
```

Try this as the temporary consumer's `src/main.rs` with the unedited host.

```rust
mod host;
use semaprax_generated_native_rust_sdk as sdk;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut sdk = sdk::NativeRustSdk::new(host::Host, &["host.math"])?;
    assert_eq!(sdk.apply(20), Err(sdk::NativeRustSdkCallError::HostFailed));
    Ok(())
}
```

To return 42, replace the stub bodies for `spx_host_dot_double` and
`spx_host_dot_adjust` with `arg_0.checked_mul(2)` and
`arg_0.checked_add(2)` respectively, each followed by
`.map_or(NativeRustSdkImportResult::HostFailure, NativeRustSdkImportResult::Success)`.
Change the assertion to `assert_eq!(sdk.apply(20)?, 42);` and rerun the
locked consumer.

### Check the Rust method signatures

To check the required Rust return type with the same
built SDK on Linux, use Bash and the same absolute `RUSTC`. The negative
control [wrong.rs](functions/wrong.rs) returns an integer from `adjust`
and must fail with E0271. The other controls try a conflicting mutable
borrow, a receiver that expires too early and an incompatible receiver
signature.

```bash
deps="$WORK/callback-consumer/target/debug/deps"
libs=("$deps"/libsemaprax_generated_native_rust_sdk-*.rlib)
[[ ${#libs[@]} == 1 && -f ${libs[0]} ]] || exit 1
probe=("$RUSTC" --edition=2021 --crate-name functions_probe --emit=metadata
       --error-format=short -L "dependency=$deps" -o "$WORK/probe.rmeta"
       --extern "semaprax_generated_native_rust_sdk=${libs[0]}")
"${probe[@]}" "$src/main.rs" || exit 1
for row in wrong:E0271 conflict:E0499 lifetime:E0597 receiver:E0631; do
    name=${row%:*}
    code=${row#*:}
    status=0
    "${probe[@]}" "$src/$name.rs" 2>"$WORK/$name.log" || status=$?
    [[ $status == 1 ]] && grep -F "error[$code]" "$WORK/$name.log" || exit 1
done
```

Check the [named host](functions/named.rs) with the same probe. Its ordinary
configuration must compile. Each variant then isolates a missing method,
an incorrect status return or a second simultaneous mutable borrow.

```bash
"${probe[@]}" "$src/named.rs" || exit 1
for row in missing_method:E0046 wrong_result:E0053 overlap:E0499; do
    name=${row%:*}
    code=${row#*:}
    status=0
    "${probe[@]}" --cfg "$name" "$src/named.rs" 2>"$WORK/$name.log" || status=$?
    [[ $status == 1 ]] && grep -F "error[$code]" "$WORK/$name.log" || exit 1
done
```
