# Inline SEMAPRAX for Rust

Keep a checked SEMAPRAX module and its Rust caller in one source file.
The [working calculator](../../examples/calculator-rust/inline/src/main.rs)
calls `sdk.apply(20)`. SEMAPRAX calls Rust's `twice` function and adds 2
with checked arithmetic. The program prints `42`.

## Create your first workspace

From the checkout root, choose a fresh destination below an existing
directory you control. The following creates a Rust calculator with a
separate bridge crate and a pinned Cargo lock file.

```sh
cargo run --locked --offline --manifest-path crates/semaprax-inline/Cargo.toml \
  --bin semaprax-inline -- new my-calculator --helper "$PWD/crates/semaprax-inline"
```

With a populated Cargo cache and the [native tools configured](#run-the-example),
run the generated application. It checks the overflow case and prints `42`.

```sh
cargo run --locked --offline --manifest-path my-calculator/Cargo.toml
```

Edit `my-calculator/src/main.rs` to change the SEMAPRAX functions beside
their Rust caller. The application declares `#![forbid(unsafe_code)]`.
Cargo builds the checked native SDK in the separate `bridge` package.

The `new` command reads no host program and invokes no build tools.
It checks the selected helper directory, manifest and library file types.
Only select a trusted checkout. Its absolute path is written into
`bridge/Cargo.toml`, so update that dependency if you move the checkout.
The default starter uses the [bundled example](../../examples/calculator-rust/inline-functions)
and creates and checks six files. Existing destinations are refused.
Use a private parent directory without concurrent writers. Creation is
not atomic and an interrupted run may leave a partial directory.

To replay the native result and the refusal of an edited declaration
against a stale bridge, run `bash scripts/opt3526.sh --starter-only /absolute/path/to/semaprax-inline`
with the native tools and an absolute `TMPDIR`.

### Start with Rust callbacks

Add `--callbacks` to create the same six files with an exact copy of
[`bound.rs`](../../examples/calculator-rust/inline-functions/bound.rs) as
`src/main.rs`. With the [preview tool](#preview-the-inline-rust-api) on
`PATH` and the [native tools configured](#run-the-example), inspect the
generated API and callback bindings before running the application.

```sh
semaprax-inline new my-callbacks --helper "$PWD/crates/semaprax-inline" --callbacks
semaprax-inline preview --rust-api < my-callbacks/src/main.rs
semaprax-inline preview --bindings < my-callbacks/src/main.rs
cargo run --locked --offline --manifest-path my-callbacks/Cargo.toml
```

The caller checks that an empty grant fails, explicitly grants
`host.math` with `math::connect(&["host.math"])?`, checks callback failure
and prints `42` on success. Review the trusted Rust callbacks before
running them. Neither preview executes them.

To replay this starter with the same prerequisites and an absolute
`TMPDIR`, run `bash scripts/opt3526.sh --callback-starter-only /abs/path/to/semaprax-inline`.

### Share the module through a Rust library

Use `--library` to create a library and binary in one Cargo package with
a separate [bridge](#keep-unsafe-code-out-of-the-caller). Choose either
`--library` or `--callbacks`. With the same tool setup, run the following
from the repository root.

```sh
semaprax-inline new my-library --helper "$PWD/crates/semaprax-inline" --library
semaprax-inline preview --source < my-library/src/lib.rs
cargo run --locked --offline --manifest-path my-library/Cargo.toml
```

This seven-file starter puts the `semaprax!` block and Rust callback in
`src/lib.rs`. The bridge calls `build_adapter("src/lib.rs")`. The binary
in `src/main.rs` imports `semaprax_calculator_inline_functions::math`,
checks that an empty grant fails and calls the library with an explicit
grant. It prints `42`.

```rust
let mut sdk = math::connect(&["host.math"])?;
println!("{}", sdk.apply(20)?);
```

Inside `semaprax!`, `mod math;` keeps the generated Rust module private
by default. Use `pub(crate) mod math;` to share it within that crate or
`pub mod math;` to expose it to other crates, including the package's
binary. These forms work with scalar, callback, owned-data and
[literal declarations](#add-a-module). Visibility changes only Rust access.
Private SEMAPRAX helpers stay private and capability checks still apply.
Keep one native SDK per final executable.

To replay the library starter with the native tools and an absolute
`TMPDIR`, run `bash scripts/opt3594.sh /absolute/path/to/semaprax-inline`.

## Write functions directly in Rust

For a pure calculation, write SEMAPRAX functions inside the macro. In
the [working example](../../examples/calculator-rust/inline-functions/src/main.rs)
the Rust caller forbids unsafe code, and a local dependency builds the bridge.

```rust
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn add(a: i64, b: i64) -> i64 { a + b }
    fn positive(n: i64) -> bool { n > 0 }
}

fn main() -> Result<(), math::Error> {
    let answer = math::add(19, 23)?;
    assert!(math::positive(answer)?);
    println!("{answer}");
    Ok(())
}
```

With the [native tools configured](#run-the-example), run
`cargo run --locked --offline --manifest-path examples/calculator-rust/inline-functions/Cargo.toml`.
The example also checks that adding one to the largest signed integer
returns a typed semantic failure. Match `math::Error::Call` with
`math::CallError` and `math::StatusClass` to inspect the status.

Use 1–32 functions with up to eight named `i64` or `bool` parameters
and a result of either type. Use lowercase ASCII names with digits and
underscores. Choose unique [direct SDK names](../../docs/NATIVE-RUST-INTEROP-V1.md#call-errors-and-free-exports).
The adapter reserves `main`, qualifies the functions as `math.add` and
`math.positive`, and generates an unexported entry for `inline.math`.
Renaming the module or function changes its ID.

Bodies end in a SEMAPRAX expression. Immutable local bindings and
[unit callback statements](#call-rust-for-its-effects) can precede it.
The helper accepts scalar operands,
calls, parentheses, comparisons, arithmetic, boolean operators,
[signed `i64` bitwise expressions](../../docs/NATIVE-RUST-INTEROP-V1.md#scalar-bitwise-expressions) and
`if` expressions. Use a [scalar `match`](#dispatch-on-a-scalar) for several cases. The SDK checks types, effects and arithmetic. No Rust
expression is evaluated by the helper. The pure block above selects no imports or
capabilities. Use the literal form below for custom IDs.
Each call uses the SDK's checked free export with fresh admission.

In [the word example](../../examples/calculator-rust/inline-functions/word.rs),
`(x | y) ^ y & mask` means `(x | y) ^ (y & mask)`. Use `&&` and `||` for
short-circuit Boolean operations. The shorthand rejects Rust borrows
and compound assignments. Run `bash scripts/opt3526.sh --word-only`
to check signed inputs, operand failure order and rejection of an edited
declaration against the old bridge.

Use `~word` for complement, `word << count` for left shift, `word >> count`
for sign fill and `i64_ushr(word, count)` for zero fill. Counts outside
0 through 63 return semantic code 7. The [byte replacement example](../../examples/calculator-rust/inline-functions/shift.rs)
checks the new byte and preservation of the rest of the word. Run
`bash scripts/opt3526.sh --shift-only` for that example and operand errors.

An SDK error at a matched body token includes the Rust location and
the generated SEMAPRAX location. When the token cannot be matched,
only the generated location is reported if available.

Run `bash scripts/opt3526.sh` with an absolute temporary directory in
`TMPDIR` to exercise the native bridge and stale declaration check.
For the two declarations above, the macro block including the final
newline costs 114 bytes and 47 tokens on both `o200k_base` and
`cl100k_base`. The equivalent literal costs 304 bytes and 101 tokens.
The [measurement](../../scripts/opt3526_tokens.py) compares the two
SDK API previews byte for byte for this example. It excludes caller code, Cargo setup and
generated artifacts. Replay with tiktoken 0.12.0, both encodings cached,
`SEMAPRAX_INLINE_BUILDER` configured and
`python3 scripts/opt3526_tokens.py /absolute/path/to/semaprax-inline`.

### Bound a signed value

Use `.min(other)`, `.max(other)` and `.abs()` on signed integers in
scalar functions, including contracts and match guards. The methods
translate to `i64_min`, `i64_max` and `i64_abs` before SDK checking.
They bind before unary operators, so `-x.abs()` negates the magnitude.
Parenthesize a computed receiver as in `(x + y).abs()`.

```rust
semaprax! {
    mod math;
    fn level(sample: i64) -> i64
        ensures (result == sample.max(-42).abs().min(42))
    {
        sample.min(42).max(-42).abs()
    }
}
```

The [complete caller](../../examples/calculator-rust/inline-functions/extrema.rs)
limits the sample before taking its magnitude, so even `i64::MIN` gives 42.
It also shows a variable interval with a `low <= high` precondition.
Calling `.abs()` directly on the minimum value returns the SDK's semantic
negation error, code 1. Both operands of a minimum or maximum run once in
source order, even when the first one determines the answer.

With the [native tools](#run-the-example) configured, run
`bash scripts/opt3526.sh --extrema-only` for both linked callers and
their stale bridge checks. Run `python3 -IB scripts/opt3526_tokens.py "$SEMAPRAX_INLINE" --extrema-only`
with cached tiktoken 0.12.0 encodings to compare the complete macro in
`extrema.rs` with explicit calls. Both encodings counted 119 tokens for
methods and 136 for functions. The SEMAPRAX source and Rust API previews
matched byte for byte. The bridge matcher still binds the authored tokens.

### Borrow text and return owned bytes

Place `owned;` directly after the module name to select the
[standalone owned-data SDK](../../docs/NATIVE-RUST-INTEROP-V1.md#standalone-owned-data-from-stdin).
Use a [separate bridge](#keep-unsafe-code-out-of-the-caller) so the
[application](../../examples/calculator-rust/inline-functions/owned.rs)
can forbid unsafe Rust.

```rust
#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod packet;
    owned;
    fn copy(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
    fn length(text: &str) -> i64 { str_len_bytes(text) }
}

fn main() -> Result<(), packet::CallError> {
    let bytes = packet::copy(b"ab")?;
    assert_eq!(bytes, b"ab");
    assert_eq!(packet::length("é")?, 2);
    Ok(())
}
```

For a single call, use a free function such as `packet::copy`. Each free
function creates a fresh SDK instance. For repeated calls, create a mutable
session and use the same short names as methods. For example, replace
`main` above with this version.

```rust
fn main() -> Result<(), packet::CallError> {
    let mut session = packet::Session::new()?;
    let bytes = session.copy(b"ab")?;
    assert_eq!(session.length("é")?, 2);
    assert_eq!(bytes, b"ab");
    Ok(())
}
```

A session reuses one safe SDK instance. Each method takes `&mut self`
and settles its own native resources before returning, even on failure.
Keep the session on one thread (`!Send` and `!Sync`). It uses no global
session state and captures no host callbacks. Both forms of `copy` return
`Result<Vec<u8>, packet::CallError>`. The error implements `Debug`, `Display` and
`std::error::Error`.
Use `private fn` for helpers that stay inside SEMAPRAX.

Inputs can be `i64`, `bool`, `&str` or `&[u8]`. The borrowed types lower to
`borrow str` and `borrow Slice<u8>`. Results can be `bool`, `i64`,
`u64` (SEMAPRAX `usize`, as returned by `byte_len(input)`), `Vec<u8>`
(SEMAPRAX `Bytes`), `Option<Vec<u8>>` or `Result<Vec<u8>, i64>`.
A [`String` result](#return-checked-utf-8-text) selects the UTF-8 profile.
The combined borrowed input limit is 65,536 bytes per call, including
arguments a branch does not read. A returned vector owns its bytes
independently of the inputs. This form excludes contracts, imports and permits.

#### Return checked UTF-8 text

Add a `String` result in an `owned;` block to receive an independent Rust
string. Both `packet::greeting()?` and `session.greeting()?` return a
`String` after the outer `CallError` check. A returned string remains valid
after the session is dropped. Use `Vec<u8>` for binary data.

```rust
semaprax! {
    mod packet;
    owned;
    private fn label() -> String { "ready\0雪🌍" }
    fn greeting() -> String { label() }
    fn copy(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
}
```

A `String` result on any function, including a private helper, selects
[the UTF-8 SDK](../../docs/NATIVE-RUST-INTEROP-V1.md#standalone-utf-8-results-from-stdin)
for the block. The v10 profile accepts a single string literal or a direct
call to a retained function for the result. Write a Rust string literal
as the entire body. Its decoded value is escaped for SEMAPRAX, including
embedded NUL. The checked SDK rejects String intrinsics such as
`string_from_str` and `string_concat`. Borrowed text still uses `&str`.

With the [native tools configured](#run-the-example) and an absolute
`TMPDIR`, run `bash scripts/opt3526.sh --utf8-only` from the checkout root
to replay the [complete Rust caller](../../examples/calculator-rust/inline-functions/utf8.rs).

#### Return optional bytes or a domain error

Add these functions inside the `owned;` block above. Use `Some(...)`,
`None`, `Ok(...)` or `Err(...)` as the entire final expression of the
function or of an arm in a complete `if`/`else` expression.

```rust
fn maybe_copy(keep: bool, input: &[u8]) -> Option<Vec<u8>> {
    if keep { Some(bytes_copy(input)) } else { None }
}
fn checked_copy(keep: bool, input: &[u8]) -> Result<Vec<u8>, i64> {
    if keep { Ok(bytes_copy(input)) } else { Err(-7) }
}
```

Both free functions and session methods keep the outer `packet::CallError`
layer. The Rust return types here are `Result<Option<Vec<u8>>, packet::CallError>`
and `Result<Result<Vec<u8>, i64>, packet::CallError>`. In `main`, one `?`
propagates a failed SDK call and leaves the application outcome intact.

```rust
assert_eq!(packet::maybe_copy(false, b"ab")?, None);
assert_eq!(packet::checked_copy(false, b"ab")?, Err(-7));
let mut session = packet::Session::new()?;
assert_eq!(session.maybe_copy(true, b"ab")?, Some(b"ab".to_vec()));
assert_eq!(session.checked_copy(true, b"ab")?, Ok(b"ab".to_vec()));
```

If your app combines SDK calls with other fallible Rust operations, use
`?` to propagate `packet::CallError` into a boxed error. Return the inner
domain result separately so the caller can still match `Err(-7)`.

```rust
type AppError = Box<dyn std::error::Error + Send + Sync>;

fn check(keep: bool, input: &[u8]) -> Result<Result<Vec<u8>, i64>, AppError> {
    let mut session = packet::Session::new()?;
    let outcome = session.checked_copy(keep, input)?;
    Ok(outcome)
}
```

Here `check(false, b"ab")` returns `Ok(Err(-7))` on a successful SDK call.
The same conversion works for free functions and UTF-8 results.

With the [preview tool](#preview-the-inline-rust-api), use `--source`
to inspect the lowered module including private helpers. For owned blocks,
`--rust-api` returns the exact `preview-owned` or `preview-owned-utf8` JSON with public exports
sorted by ID. The signatures describe the underlying SDK methods.
The inline helper generates the short free functions and `Session` methods
during the Cargo build. `--bindings` returns the v1 report with empty capabilities
and bindings. The same `--diagnostic-json` option applies.

With the [native tools configured](#run-the-example) and an absolute
`TMPDIR`, run `bash scripts/opt3526.sh --owned-only` from the repository root.

### Keep a helper private

Use `private fn` for a helper that other SEMAPRAX functions can call
without adding a Rust SDK entry point. The [complete caller](../../examples/calculator-rust/inline-functions/private.rs)
prints 42 from `math::apply(20)?`.

```rust
semaprax! {
    mod math;
    private fn double(x: i64) -> i64 { x + x }
    fn apply(x: i64) -> i64 { double(x) + 2 }
}
```

Ordinary `fn` still selects an export. Keep at least one export and at
most 32 functions including helpers. Both forms keep their stable IDs,
share the same namespace with imports and use the same checked bodies.
Rust cannot call `math::double` through this bridge. The selection
controls the generated API and provides no source confidentiality.

For a helper that calls Rust, declare the callback effects in its
`uses` clause. The single-file checker can derive an omitted `uses`
on a caller of the helper from permitted effects. An explicitly
narrower caller fails with `SPX-E102`. Runtime grants remain mandatory.

With the native tools configured and an absolute `TMPDIR`, run
`bash scripts/opt3526.sh --private-only`. The [measurement](../../scripts/opt3526_tokens.py)
accepts `--private-only` after the executable path. The block above
takes 121 bytes and 46 tokens, compared with 288 bytes and 93 tokens
for the literal with the same SDK API preview. Both encodings agree.

## Check arguments and results at the boundary

Use a parenthesized `requires` clause to check arguments before execution.
Use `ensures` to check the returned value before the bridge publishes it.
For example, the following function accepts nonnegative dividends and
positive divisors.

```rust
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn divide(a: i64, b: i64) -> i64
        requires (a >= 0)
        requires (b > 0)
        ensures (result >= 0)
    {
        a / b
    }
}
```

On an exported function, put any `uses { ... }` first, then all `requires`
clauses and finally all `ensures` clauses. Each predicate uses the same
scalar expression syntax as the body and must produce a Boolean. Only a
postcondition can refer to the function's `result`. The verifier rejects
Rust callbacks inside a predicate, even if the body can call them.
A failed postcondition prevents publication of the value. It cannot undo
effects that already happened in the body.

The [native replay](../../examples/calculator-rust/inline-functions/contracts.rs)
deliberately violates each kind of contract. A zero divisor returns
`math::StatusClass::Contract` with code 1 before division. A negative
quotient breaks the example's positive-result promise and returns code 2.
Both are non-retryable. A later call with `84` and `2` returns `42`.
Run `bash scripts/opt3526.sh --contracts-only` with the native tools
configured to check both codes and rejection of a stale bridge after
changing only the postcondition.

### Match cases in a contract

Use a whole `match` as a predicate when different inputs have different
obligations. In [this classifier](../../examples/calculator-rust/inline-functions/predicates.rs),
negative inputs require an enabled caller. The upper endpoint 9 belongs
to the middle case only when the guard succeeds.

```rust
semaprax! {
    mod math;
    fn category(x: i64, enabled: bool) -> i64
        requires (match x { ..0 => enabled, _ => true })
        ensures (match x {
            ..0 => result == -1,
            0..=9 if enabled => result == 42,
            _ => result == 0,
        })
    {
        if x < 0 { -1 } else if enabled && x < 10 { 42 } else { 0 }
    }
}
```

Match a named scalar and give each arm a Boolean expression without
braces. End with an unguarded `_`. Cases use the [same pattern rules](#dispatch-on-a-scalar)
as the body. The SDK checks types and purity. Use a body match for
computed selectors or arms containing statements.

Run `bash scripts/opt3526.sh --predicates-only` for the linked caller
and stale bridge check. The [token comparison](../../scripts/opt3526_tokens.py)
accepts `--predicates-only` after the executable path. The file's macro
uses 106 tokens versus 116 for nested conditionals on both encodings.
The generated source and Rust API previews agree byte for byte.
[Replay the proof](../../scripts/graph_review/VERIFY-CONTRACTS.md#match-predicates-in-rust)
to see the effect of excluding 9 from the body.

### Prove the embedded functions

Check the [status example](../../examples/calculator-rust/inline-functions/proved.rs)
with the [contract checker](../../scripts/graph_review/VERIFY-CONTRACTS.md#prove-semaprax-inside-a-rust-file).
Pass the Rust file directly with `--rust-source`. The checker reads the
SDK-admitted SEMAPRAX source and checks the public function, its private
helper and the entry. No extraction step or Cargo build is needed.

Use [inline refinement](../../scripts/graph_review/REFINEMENT.md#review-embedded-semaprax-in-rust)
with `--rust-before` and `--rust-after` to distinguish a changed return
from a weaker guarantee. With one file, `--rust-source` can demonstrate
a second allowed answer without editing the host.

When pure scalar shorthand includes an `ensures` clause, the generated
entry now declares `ensures (result == 0)` for its constant return. This
changes the generated source digest. Regenerate any receipts for those
modules. Every authored function still needs its own guarantee.

Run `bash scripts/opt3526.sh --proved-only` with the [native tools](#run-the-example)
and an absolute `TMPDIR` to check the compiled Rust caller separately.
It checks three codes with the guard enabled and disabled, neighboring
values and signed extremes.
The script also checks that changing one match arm invalidates the bridge.

## Call a Rust function from the block

The [callback example](../../examples/calculator-rust/inline-functions/callback.rs)
uses the same bridge. The caller supplies the Rust implementation and
grants the capability when creating the SDK.

```rust
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure infallible;
    fn apply(value: i64) -> i64 uses { host.math } { twice(value) + 2 }
}

fn twice(value: i64) -> i64 {
    value.checked_mul(2).expect("host doubling overflow")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let host = math::Functions { twice };
    let mut sdk = math::NativeRustSdk::new(host, &["host.math"])?;
    println!("{}", sdk.apply(20)?);
    Ok(())
}
```

The block selects `math.twice` and `math.apply` in `inline.math`. It
reserves `math.host` for the interface and `math.main` for the private
entry. Imported and exported functions share a name space. Select 1–32
imports after a nonempty `permit` set. Each import declares a nonempty
`effects` set and either `failure infallible;` or a status domain such
as `failure status "host.math.v1";`. A status callback supplied to
`Functions` returns `Result<T, math::ImportError>`. Functions using
an effect declare it in `uses`.
List each set once in sorted order with no duplicates. Effects and
uses must be subsets of the selected capabilities.

The helper never infers a runtime grant. With no grant, SDK admission
fails before the Rust callback runs. The callback runs with the Rust
process's authority. A later checked failure does not undo its effects.

`bash scripts/opt3526.sh` runs the example callers in a disposable copy of
the same package. It checks the missing grant, overflow and successful
result, then asks Rust to reject the old bridge after changing only
the failure policy. Use the literal form for custom IDs, effect-free
imports or a more complex module.

The [same measurement](../../scripts/opt3526_tokens.py) counts 227 bytes
and 66 tokens for this callback block, compared with 477 bytes and 136
tokens for its explicit equivalent. Both encodings agree. The comparison
covers the declarations through the closing newline and verifies identical
SDK API previews. It excludes the trusted host implementation and grants.

### Bind imports to functions in the caller

When every callback has a fixed Rust implementation, put `bind` after
each failure policy. The [complete caller](../../examples/calculator-rust/inline-functions/bound.rs)
defines `host::double` and `host::record` in the application crate.

```rust
use math_bridge::semaprax;

semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure status "host.math.v1" bind crate::host::double;
    import rust fn notify(value: i64) -> ()
        effects { host.math }
        failure infallible bind crate::host::record;
    fn apply(value: i64) -> i64 uses { host.math } {
        let result_value = twice(value);
        notify(result_value);
        result_value + 2
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut sdk = math::connect(&["host.math"])?;
    println!("{}", sdk.apply(20)?);
    Ok(())
}
```

Bind every import in the block or omit all bindings and supply
`math::Functions` manually as above. Each path starts with `crate::`
followed by one to eight plain identifiers using lowercase ASCII letters,
digits and underscores. Rust resolves the paths in the caller and checks
them as safe function pointers. Here `double` must match
`fn(i64) -> Result<i64, math::ImportError>` and `record` must match
`fn(i64) -> ()`.

The generated `math::connect` still requires explicit runtime grants.
Review the Rust functions as trusted host code. The [SDK preview](#preview-the-inline-rust-api)
is unchanged by binding. It omits the Rust paths and `connect` helper
and never runs the functions. Use the [bindings preview](#preview-rust-bindings)
to inspect the selected host paths.

With the [native tools configured](#run-the-example) and an absolute
`TMPDIR`, run `bash scripts/opt3526.sh --bound-only` from the repository root.

### Bind short Rust closures

For a small callback, replace the `twice` declaration above with an inline
closure. You can keep `notify` bound to `crate::host::record`.

```rust
import rust fn twice(value: i64) -> i64
    effects { host.math }
    failure infallible bind { |x| x.saturating_mul(2) };
```

To report overflow instead, use a status policy and return
`Result<i64, ImportError>`. The closure runs inside the generated `math`
module. Refer to `ImportError` directly and use `crate::` for application
items.

```rust
import rust fn twice(value: i64) -> i64
    effects { host.math }
    failure status "host.math.v1" bind {
        |x| x.checked_mul(2).ok_or(ImportError {
            code: core::num::NonZeroU32::new(17).unwrap(),
            retryable: false,
        })
    };
```

Each `bind { ... }` takes exactly one synchronous Rust closure. Outer
attributes and `$` punctuation are forbidden. Rust checks the closure
against the import's safe function pointer type, so it cannot capture
local variables. Review it as trusted Rust host code. You still need
explicit grants through `math::connect`.

The private bridge matcher checks the exact declaration tokens, including
the closure body. Editing only those tokens invalidates the old matcher
(`SPX-INLINE004`). The helper never executes the closure, sends its body to
the SDK builder or prints it in any preview.

With the [native tools configured](#run-the-example) and an absolute
`TMPDIR`, run `bash scripts/opt3526.sh --closures-only` from the repository
root to replay the [closure example](../../examples/calculator-rust/inline-functions/closures.rs).

### Share mutable host state across callbacks

In a scalar block, put `state crate::Host;` immediately after `permit`
and bind every import. Each callback receives `&mut Host` before its
declared arguments. This lets a method and a closure share one object
without capturing local variables.

```rust
use math_bridge::semaprax;

pub struct Host {
    events: Vec<i64>,
}

impl Host {
    fn twice(&mut self, value: i64) -> i64 {
        value.saturating_mul(2)
    }
}

semaprax! {
    mod math;
    permit { host.math }
    state crate::Host;
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure infallible bind crate::Host::twice;
    import rust fn notify(value: i64) -> ()
        effects { host.math }
        failure infallible bind { |host, x| host.events.push(x) };
    fn apply(value: i64) -> i64 uses { host.math } {
        let doubled = twice(value);
        notify(doubled);
        doubled + 2
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut host = Host { events: Vec::new() };
    {
        let mut sdk = math::connect(&mut host, &["host.math"])?;
        assert_eq!(sdk.apply(20)?, 42);
        assert_eq!(sdk.apply(3)?, 8);
    }
    assert_eq!(host.events, [40, 6]);
    Ok(())
}
```

The state path starts with `crate::`, followed by zero to seven lowercase
module segments and an ASCII UpperCamelCase type name, such as
`crate::app::EventLog`. You can also bind an ordinary function such as
`crate::host::double` if its first parameter is `&mut Host`.

The connection borrows only the host. Reuse it for successive calls,
then drop it before accessing the host directly or connecting again.
Every connection still requires explicit grants. Callbacks run with the
Rust process's authority. In this example, if `doubled + 2` overflows,
the event already appended by `notify` remains. Check the host state
before retrying a failed operation.

The state declaration changes only the Rust adapter. The SEMAPRAX source,
SDK API and native ABI stay the same. With the [native tools configured](#run-the-example)
and an absolute `TMPDIR`, run `bash scripts/opt3526.sh --state-only` from
the repository root to replay the [state example](../../examples/calculator-rust/inline-functions/state.rs).

### Reuse a callback result

Bind the result of a Rust call before using it twice. In this example the
condition and the calculation both use the same value of `doubled`.

```rust
semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure status "host.math.v1";
    fn apply(value: i64) -> i64 uses { host.math } {
        let doubled = twice(value);
        let adjusted = doubled + 2;
        if doubled > 0 { adjusted } else { twice(1) }
    }
}
```

Before the final expression, you can interleave immutable
`let name = expression;` bindings with unit callback statements.
Each runs once in order. A failure stops the function before any later
initializer, call or branch. The final expression has no semicolon.
The same rules apply [inside conditional branches](#choose-callbacks-in-a-branch).

The [Rust caller](../../examples/calculator-rust/inline-functions/locals.rs)
returns a host error for nonpositive products. Run
`bash scripts/opt3526.sh --locals-only` to check a refused grant, one
failed call and one successful call returning 42, then reject the old
bridge after editing only the initializer. The [matched declarations](../../scripts/opt3526_tokens.py)
have identical SDK API previews. This block costs 351 bytes and 96 tokens
on both encodings above, versus 585 bytes and 165 tokens for the literal.

### Call Rust for its effects

When a Rust callback has no return value, declare its result as `()`
or `unit` and end the call with a semicolon. Only imports accept these
result types. The exported function still returns `i64` or `bool`.

```rust
semaprax! {
    mod math;
    permit { host.events }
    import rust fn record(value: i64) -> ()
        effects { host.events } failure status "host.events.v1";
    import rust fn notify(value: i64) -> unit
        effects { host.events } failure infallible;
    fn apply(value: i64) -> i64 uses { host.events } {
        record(value);
        notify(value);
        value + 2
    }
}
```

The [Rust caller](../../examples/calculator-rust/inline-functions/unit.rs)
supplies `record` returning `Result<(), math::ImportError>` and `notify`
returning `()`. Grant `host.events` explicitly when constructing the SDK.
If `record` returns an error, `notify` never runs. Effects already
performed by Rust remain, even if the final addition overflows.

With the [native tools configured](#run-the-example) and an absolute
`TMPDIR`, run `bash scripts/opt3526.sh --unit-only` from the repository root.

### Choose callbacks in a branch

Each `if` or `else` arm can interleave immutable bindings and unit callback
statements before its required final expression. This also works in nested
conditionals and `let` initializers. Arbitrary statement blocks are unsupported.
Contract predicates remain expression-only.

The [branch example](../../examples/calculator-rust/inline-functions/branches.rs)
uses the two imports above with this definition of `apply`.

```rust
fn apply(value: i64) -> i64 uses { host.events } {
    let result_value = if value == 0 {
        40
    } else {
        record(value);
        let adjusted = value + 1;
        if adjusted > 1 { notify(adjusted); adjusted } else { 0 }
    };
    result_value + 2
}
```

Only the selected arm runs. Input `0` returns `42` without callbacks.
For `-1` or `7`, `record` logs the call and returns a typed import error.
Even though `7` would reach the notification on success, the failure
prevents it. Input `39` calls `record(39)` then `notify(40)` and returns
`42`. Replay with `bash scripts/opt3526.sh --branches-only` using the
same native tools and scratch directory settings.

The statement form applies to a complete conditional used as a binding
initializer or the final expression of a function or arm. For a call
argument, bind the conditional result first. Conditions and callback
arguments themselves still use the expression-only syntax.

For the branch example at `f9067fe05`, the inline declaration was 657
bytes and 154 / 153 tokens with `o200k_base` / `cl100k_base`. The
equivalent literal was 897 bytes and 236 / 235 tokens. The
[measurement](../../scripts/opt3526_tokens.py) checks identical SDK
previews first. Pass `--branches-only` after the executable path to
repeat this pair with tiktoken 0.12.0. Counts exclude the Rust caller
and build files.

### Dispatch on a scalar

Use a named selector when the arm bodies need its value.
The [working caller](../../examples/calculator-rust/inline-functions/dispatch.rs)
declares both callbacks and grants the SDK `host.events`.

```rust
fn apply(value: i64) -> i64 uses { host.events } {
    let tag = select(value);
    match tag {
        -1 => { record(-1); 1 / (tag + 1) },
        0 => { record(0); 42 },
        _ => { record(tag); tag + 2 },
    }
}
```

For `40` the caller observes one selection, one recording and the result
`42`. For `-1` the recording precedes the checked division error. The
helper emits an `if` chain over the immutable name. It never repeats the
call. The Rust matcher still checks the original declaration, including
the arm bodies. Replay with `bash scripts/opt3526.sh --dispatch-only`
using the [native tools](#run-the-example) and an absolute `TMPDIR`.

Use `match` as the last expression of a scalar function or branch, as
the [initializer for a local](#reuse-a-match-result) or as a
[parenthesized operand](#use-a-match-in-an-expression). Separate
arms with commas. The last comma is optional. Use `true`, `false`, a [range](#match-a-range)
or signed decimal `i64` literals in canonical form (no separators,
suffixes, leading zeros or negative zero). For local bindings, unit
callbacks or a nested match, wrap the arm in braces.

Group literals with `|` and use `if` to decide whether to take the arm.
In the [guarded caller](../../examples/calculator-rust/inline-functions/guarded.rs)
the SDK calls Rust's `allow` once for a member of the group and skips
it entirely for other values.

```rust
match tag {
    1 | 2 | 3 if allow(tag) => { record(42); 42 },
    1 | 2 | 3 => { record(0); 0 },
    _ if tag < 0 => { record(-1); -1 },
    _ => 0,
}
```

A false guard continues to the next arm. An error from `allow` stops
the call before `record`. The caller tests both paths and a later
successful call with `bash scripts/opt3526.sh --guarded-only`.

Include at least one literal or range and finish with an
unguarded `_`. Each literal, range and guarded `_` counts once toward
the limit of 32. Use one literal type throughout. Binding patterns
remain unsupported.

### Test membership in a pattern

Use `matches!` when you need a Boolean in a larger expression. The
[linked caller](../../examples/calculator-rust/inline-functions/membership.rs)
checks the same condition with a separate postcondition.

```rust
semaprax! {
    mod math;
    fn accepted(code: i64, enabled: bool) -> bool
        ensures (result == (enabled && ((code >= 200 && code <= 299) || code == 304)))
    {
        matches!(code, 200..=299 | 304 if enabled && 1 / code >= 0)
    }
}
```

The division runs only for a matching code with `enabled` set. Zero
returns false. The helper translates this one spelling into grouped
Boolean comparisons. It never runs a Rust macro. Use a scalar name
as the first argument. Bind a computed value with `let` first so its
effects and failures occur once. Write up to 32 disjoint literals or
ranges of a single type, an optional `if` guard and an optional trailing
comma. A scalar pattern cannot be a wildcard or binding. The same
expression works in `requires` and `ensures` with the usual purity checks.

Use `bash scripts/opt3526.sh --membership-only` for the caller and stale
bridge check. Run `python3 -IB scripts/opt3526_tokens.py "$SEMAPRAX_INLINE" --membership-only`
with the [native tools](#run-the-example) and both encodings cached.
The complete declaration used 245 bytes and 78 tokens versus 261 bytes
and 83 tokens for the explicit comparisons. Both encodings agreed with
tiktoken 0.12.0. Checked source and Rust API previews matched exactly.
The [proof replay](../../scripts/graph_review/VERIFY-CONTRACTS.md#membership-in-rust)
also checks a one-code error at the upper endpoint.

### Test several values together

The [retry example](../../examples/calculator-rust/inline-functions/retry.rs)
checks a status code and a zero-based attempt number. It allows up to
three attempts for 408, 429 and 5xx, but only the first for 409.

```rust
matches!((code, attempt), (408 | 429 | 500..=599, 0..3) | (409, 0) if enabled && 1 / code >= 0)
```

The division tests guard evaluation. Passing zero skips it. The guard
runs once after a whole tuple matches. Each field can contain disjoint
alternatives, including ranges. A wildcard skips that field in one row,
as in `matches!((code, enabled), (200, _) | (304, true))`. Every
position needs a concrete pattern somewhere so the SDK checks each
selector. Alternatives must be disjoint as tuples. For example,
`(200, _)` overlaps `(200, true)`.

Use two to eight distinct scalar names. Bind calls to locals first.
Each position has a single type across rows. The limit of 32 counts
every written literal, range and wildcard. This form also works in
contracts. It expands to grouped comparisons in place and passes only
scalars through the bridge.

With the [native tools](#run-the-example) configured, run
`bash scripts/opt3526.sh --retry-only` for 182 comparisons with Rust
and the stale matcher check. To compare declarations, run
`python3 -IB scripts/opt3526_tokens.py "$SEMAPRAX_INLINE" --retry-only`
with both tiktoken 0.12.0 encodings cached. The full macro used 375
bytes and 130 tokens against 434 bytes and 142 tokens for explicit
comparisons on both encodings. The source and Rust API previews matched
byte for byte. The [proof](../../scripts/graph_review/VERIFY-CONTRACTS.md#retry-policies-in-rust)
checks the declared policy independently.

### Match a range

Use `a..b` to exclude the upper bound or `a..=b` to include it.
Each written endpoint must be a canonical signed decimal `i64` literal.
The [status classifier](../../examples/calculator-rust/inline-functions/ranges.rs)
accepts 299 and 305 when enabled and skips 300 and 306.

```rust
match code {
    100..200 => 10,
    200..300 | 304..=305 if enabled => 42,
    _ => 0,
}
```

For a [one-sided range](../../examples/calculator-rust/inline-functions/tails.rs),
omit either bound. Each arm below needs only one comparison before
its optional guard.

```rust
match code {
    ..=0 if enabled => 1,
    ..-10 => -1,
    100.. => 42,
    _ => 0,
}
```

With the guard off, `-11` returns `-1` and `-10` returns `0`.
Use `_` for the fallback. Bare `..`, empty or reversed ranges and
`..=` without an upper bound fail. Two written bounds need two comparisons.
Cases cannot overlap within a group or cover any value from an
earlier unguarded case. After a guarded case a later arm may test
the same values again.

Run `bash scripts/opt3526.sh --ranges-only` for the linked caller and
stale endpoint check. To [prove the embedded function](../../scripts/graph_review/VERIFY-CONTRACTS.md#signed-range-matches),
use the same Rust file with `--rust-source`. Use `--tails-only` and
`tails.rs` for the one-sided example.

### Match a computed value

Use a scalar call, arithmetic or a comparison directly after `match`.
The [callback example](../../examples/calculator-rust/inline-functions/computed.rs)
runs `select` once even when the first guard fails.

```rust
match select(value) + 1 {
    1 | 2 if allow(value) => { record(42); 42 },
    1 | 2 => { record(0); 0 },
    _ => 0,
}
```

If `select` returns the largest signed word, addition fails before
`allow` or `record` can run. A later call can reuse the same SDK instance.
The helper binds the expression to a fresh immutable local at the match
site. It skips identifiers throughout the declarations, including inside
nested arms. A bare name keeps its existing conditional expansion.
The first top-level opening brace starts the arms. Parenthesize a selector
containing an `if` expression.

Run `bash scripts/opt3526.sh --computed-only` for the callback and the
[pure classifier](../../examples/calculator-rust/inline-functions/lowbits.rs).
The script links both callers and checks that an edited selector fails
against each old bridge. The [proof example](../../scripts/graph_review/VERIFY-CONTRACTS.md#computed-scalar-matches)
uses only the pure classifier.

### Reuse a match result

A whole `match` can initialize an immutable local. The
[callback example](../../examples/calculator-rust/inline-functions/match-local.rs)
records the selected arm, records the next score and reuses the saved
score for its return value.

```rust
let score = match select(value) + 1 {
    1 | 2 if allow(value) => { record(7); 40 },
    1 | 2 => { record(0); 0 },
    _ => 0,
};
let next = score + 1;
record(next);
score + 2
```

For input zero, Rust sees `select(0)`, `allow(0)`, `record(7)` and
`record(41)` in order. The result is 42. For the largest signed word
the addition overflows after `select`. The guard, arms and following
statements never run. Use the same form inside a branch. Finish the
binding with a semicolon and use the local in later expressions.

Run `bash scripts/opt3526.sh --match-local-only` for the callback and
the [pure classifier](../../examples/calculator-rust/inline-functions/match-reuse.rs).
Both linked callers also check an edit against the old bridge. The
[proof check](../../scripts/graph_review/VERIFY-CONTRACTS.md#match-results-in-local-bindings)
covers the pure classifier.

### Use a match in an expression

To add a score, use the result of a match directly.

```rust
2 + (match code { 200..=299 | 304 if enabled => 40, _ => 0 })
```

The [score example](../../examples/calculator-rust/inline-functions/operand.rs)
returns 42 for enabled codes in the range or at 304. Every other input
gets 2. A match can also appear in a call, a comparison or a lazy
Boolean operand. Put parentheses around the match. The selector must be
a name, and the arms must be expressions. End with an unguarded `_`.
Use a [local](#reuse-a-match-result) for computed selectors or arm blocks.

The [callback example](../../examples/calculator-rust/inline-functions/operand-callback.rs)
evaluates `before(value) + 1` first. An overflow stops the expression
there. Otherwise only 0 and 1 reach `allow`, and only a true guard calls
`chosen`. Run both callers and check stale bridges with
`bash scripts/opt3526.sh --operand-only`.

The [proof](../../scripts/graph_review/VERIFY-CONTRACTS.md#arithmetic-over-a-match-in-rust)
checks the score for every signed input. For source cost, run
`python3 -IB scripts/opt3526_tokens.py "$SEMAPRAX_INLINE" --operand-only`.
The two forms produced byte-identical SEMAPRAX and Rust API previews.
With tiktoken 0.12.0, both o200k_base and cl100k_base counted 92 tokens
for the match declaration and 100 for the conditional.

### Compare declaration sizes

For eight HTTP status codes, the declaration used 301 bytes and 92 tokens
with either o200k_base or cl100k_base. The inline conditional chain used
310 bytes and 109 tokens. The [comparison](../../scripts/opt3526_tokens.py)
requires identical emitted source and SDK API previews. Run it with the
path to `semaprax-inline`, then `--dispatch-only`, using tiktoken 0.12.0.

For five HTTP status bands, `--ranges-only` measured 261 bytes and 82
tokens for the range match versus 307 bytes and 104 tokens for the
conditional chain in both encodings. Each count covers the declaration
including its final newline. Both SDK previews and emitted modules
matched byte for byte. This comparison excludes the Rust caller, build
setup and generated code.

For the contracted classifier, `--tails-only` measured 346 bytes and
109 tokens with one-sided ranges versus 406 bytes and 133 tokens with
explicit `i64` extremes in both encodings. The script checks that the
emitted source drops exactly three redundant comparisons. The SDK
previews must have different digests and otherwise match byte for byte.

### Handle a fallible callback

The [status example](../../examples/calculator-rust/inline-functions/status.rs)
declares `failure status "host.math.v1";` and supplies a Rust function
returning `Result<i64, math::ImportError>`. Run
`bash scripts/opt3526.sh --status-only` with the same native tools and
scratch settings. The caller denies a missing grant before the first
dispatch. It then uses a single SDK instance for five calls.

| Input | Result |
| --- | --- |
| `-1` | Import failure in `host.math.v1`, code 17, retryable |
| `0` | Same domain and code, permanent failure |
| `i64::MAX` | Rust doubling panics. The bridge reports `HostPanicked` |
| `i64::MAX / 2` | Rust doubling succeeds. SEMAPRAX addition overflows with semantic code 2 |
| `20` | Success with `42` |

The call count advances exactly once per input. The caller decides
whether a retry is safe. A retryable status cannot undo a host effect.
The deliberate panic uses Rust's unwinding configuration. An aborting
process cannot recover through the bridge.

The status declaration takes 238 bytes and 69 tokens versus 488 bytes
and 139 tokens for the matching literal. The [comparison](../../scripts/opt3526_tokens.py)
uses the same two encodings and checks identical Rust API previews.
Changing just the failure domain invalidates the saved bridge even when
the Rust function signature stays the same.

## Preview the inline Rust API

Before building the application, inspect its export signatures, callback
fields, required capabilities and crossing bounds. From the repository
root, build the helper once with a populated offline Cargo cache.

```sh
cargo build --locked --offline --manifest-path crates/semaprax-inline/Cargo.toml \
  --bin semaprax-inline --target-dir target/inline-tools
```

With a trusted `semaprax-native-rust-sdk` from this revision on your
`PATH`, set its absolute path and pass the entire UTF-8 Rust file on stdin.

```sh
export SEMAPRAX_INLINE_BUILDER="$(command -v semaprax-native-rust-sdk)"
target/inline-tools/debug/semaprax-inline preview --rust-api \
  < examples/calculator-rust/inline-safe/src/main.rs
```

Look for the `math.apply` export, `host.double` import and `host.math`
capability. The command accepts one top-level `semaprax!` declaration under
the [same input limits](#input-limits) as the Cargo helper. It clears the
builder environment. Scalar and literal blocks use
`preview --stdin --rust-api --diagnostic-json` with the selected IDs and
capabilities. [Owned blocks](#borrow-text-and-return-owned-bytes) use
`preview-owned --stdin --diagnostic-json` with sorted public export IDs.
A block with `String` results selects `preview-owned-utf8` with the same flags.
Only the resulting SEMAPRAX module goes to the builder's stdin.
Successful stdout matches the corresponding
[direct API preview](../../docs/NATIVE-RUST-INTEROP-V1.md#preview-the-generated-rust-api)
byte for byte. Malformed or duplicate declarations and missing required
capabilities fail without a partial report.

Preview runs no Cargo commands, expands no macros, follows no Rust modules
and writes no SDK. It neither executes nor type-checks Rust callbacks.
For blocks with imports, the application still needs to supply the callbacks
and explicitly grant the required capabilities at runtime.

### Preview Rust bindings

With the same trusted builder configured, use `preview --bindings` instead
of `preview --rust-api` to inspect the caller's explicit bindings.

```sh
target/inline-tools/debug/semaprax-inline preview --bindings \
  < examples/calculator-rust/inline-functions/bound.rs
```

Only after the SDK accepts the preview does this read-only command
write one compact JSON line followed by LF.

```json
{"bindings":[{"fallible":true,"name":"twice","parameters":["i64"],"path":"crate::host::double","result":"i64"},{"fallible":false,"name":"notify","parameters":["i64"],"path":"crate::host::record","result":"unit"}],"capabilities":["host.math"],"module":"math","schema":"semaprax.inline-bindings.v1"}
```

Bindings follow declaration order and parameters keep their original
order. Both `()` and `unit` appear as `"unit"`. Without explicit bindings,
`bindings` is empty. The report reveals the Rust paths locally. The helper
never sends them to the SDK builder. Rust resolves the paths and checks
the signatures when you build the caller.

Blocks with [host state](#share-mutable-host-state-across-callbacks) use
`semaprax.inline-bindings.v3`. The report adds a top-level `state` string
such as `"state":"crate::Host"`. Each `parameters` array lists only the
declared arguments, excluding the Rust receiver.

Without `state`, blocks containing a closure use `semaprax.inline-bindings.v2`.
Blocks with only paths or no bindings keep `semaprax.inline-bindings.v1`.
In both v2 and v3, closures have `"path":null` and Rust paths remain strings.

### Inspect the SEMAPRAX source

Use `semaprax-inline preview --source [--diagnostic-json]` or the library
function `semaprax_inline::write_source(input, output)` with the same
configured builder. Only after the SDK preview succeeds do you receive
the exact SEMAPRAX bytes sent to it, decoded from the literal or lowered
from shorthand. The helper adds no SDK report or trailing newline.
Rust-only `state` and `bind` clauses and host items are absent.

Treat the source and its graph as private. They can include authored text
and private helpers. From a trusted checkout with `semaprax` on `PATH`,
inspect the bound example in a temporary directory. The graph command
runs only if extraction succeeds.

```sh
(
  set -e
  umask 077
  dir=$(mktemp -d ./inline-preview.XXXXXXXX)
  trap 'rm -rf "$dir"' EXIT
  target/inline-tools/debug/semaprax-inline preview --source \
    < examples/calculator-rust/inline-functions/bound.rs > "$dir/math.spx"
  semaprax graph "$dir/math.spx"
)
```

To check both the bound and conditional examples, set `TMPDIR` to an
absolute private scratch directory. From the repository root run

```sh
python3 scripts/opt3563.py "$PWD/target/inline-tools/debug/semaprax-inline" "$(command -v semaprax)"
```

The replay checks import types, failure policies, branch placement and
checked addition sites in the graph. It verifies that neither the Rust
file nor the extracted module changes during inspection.

### Read preview diagnostics as JSON

Add `--diagnostic-json` to any preview command when an editor or script
needs a failure code and source positions. Success writes the same
bytes to stdout. A preview failure exits with 1, leaves stdout empty and
writes one JSON line with sorted keys to stderr. Invalid command-line
usage exits with 2 and writes ordinary usage text to stderr.

To see a configuration failure, omit the builder for just this invocation.

```sh
env -u SEMAPRAX_INLINE_BUILDER target/inline-tools/debug/semaprax-inline \
  preview --rust-api --diagnostic-json < examples/calculator-rust/inline-safe/src/main.rs
```

```json
{"code":"SPX-INLINE001","rust":null,"schema":"semaprax.inline-diagnostic.v1","sdk_code":null,"semaprax":null}
```

`code` identifies the inline failure. For `SPX-INLINE003`, `sdk_code` can
identify the underlying error, such as `SPX-T202`. The `rust` and
`semaprax` positions refer to the original Rust input and the generated
or decoded SEMAPRAX module respectively. Each position has one-based
`line` and `column` values. Columns count Unicode scalar values.

Unavailable fields are `null`. For `SPX-INLINE001` and `SPX-INLINE002`,
all three optional values are null. An escaped source literal or an
unmatched generated token can leave only the SEMAPRAX position. The
report omits source excerpts and raw builder stderr.

Inside `Some(bytes_copy(missing))`, a diagnostic on `missing` points to
that identifier in Rust even though the generated variant contains a
type path and a field name. The same mapping applies to `Ok` and `Err`.
The generated type, field label and braces have no Rust position.

## Run the example

Use a local checkout, a populated offline Cargo cache and an installed
`semaprax-native-rust-sdk` builder from this revision. Set `RUSTC`, `CLANG`
and `SEMAPRAX_ARCHIVER` to the absolute paths of the native tools
([macOS setup](../../examples/calculator-rust/README.md#configure-macos-builds)).
Use the real executables on a machine matching the Rust target.
From the repository root, run the following.

```sh
export SEMAPRAX_INLINE_BUILDER="$(command -v semaprax-native-rust-sdk)"
cargo run --locked --offline --manifest-path examples/calculator-rust/inline/Cargo.toml
```

## Add a module

Add a local build dependency to your Rust package. Adjust the path to
the checkout.

```toml
[build-dependencies]
semaprax-inline = { path = "../semaprax/crates/semaprax-inline" }
```

In `build.rs`, call the helper once.

```rust
fn main() {
    semaprax_inline::build("src/main.rs");
}
```

In `src/main.rs`, place the include before a single top-level declaration.
The lists select stable declaration IDs. For a module without callbacks,
leave both `imports` and `capabilities` empty.

```rust
include!(concat!(env!("OUT_DIR"), "/semaprax_inline.rs"));

semaprax! {
    mod math;
    exports ["math.add"];
    imports [];
    capabilities [];
    source r#"module inline.math;

@id("math.add")
fn add(a: i64, b: i64) -> i64 { a + b }

@id("math.main")
fn main() -> i64 { 0 }
"#;
}

fn main() -> Result<(), math::exports::Error> {
    println!("{}", math::exports::add(19, 23)?);
    Ok(())
}
```

For callbacks, declare each `import rust fn` and its effects inside
the literal. List its stable ID and capability in the declaration, then
bind the Rust function and grant the same capability at runtime.

```rust
let host = math::Functions { double: twice };
let mut sdk = math::NativeRustSdk::new(host, &["host.math"])?;
println!("{}", sdk.apply(20)?);
```

See the [complete callback declaration](../../examples/calculator-rust/inline/src/main.rs).
The Rust host remains trusted. Its code executes with the authority of the
Rust process. The [native SDK](../../docs/NATIVE-RUST-INTEROP-V1.md#public-native-rust-sdk-v1-phase-c)
retains its checks, including explicit capability admission, same-thread
calls, the crossing limit and status propagation. Rust callbacks can have
effects before a later SEMAPRAX operation fails.

## Share a SEMAPRAX file

Keep a single `.spx` next to the Rust project when another caller already
uses that source. The [request example](../../examples/request-web/consumer.rs)
calls the same function as the browser, Swift and Kotlin clients.

In `build.rs`, select both files explicitly. Both paths start at the
application package root.

```rust
fn main() {
    semaprax_inline::build_with_module("src/main.rs", "requests.spx");
}
```

In `src/main.rs`, use the marker `source file;` and select stable IDs.

```rust
include!(concat!(env!("OUT_DIR"), "/semaprax_inline.rs"));

semaprax! {
    mod requests;
    exports ["requests.step"];
    imports [];
    capabilities [];
    source file;
}

fn main() -> Result<(), requests::exports::Error> {
    let waiting = requests::exports::step(0, 0, 2)?;
    assert_eq!(requests::exports::step(waiting, 2, 2)?, 10);
    Ok(())
}
```

For `#![forbid(unsafe_code)]`, put the include in a bridge crate and use
[`build_adapter_with_module`](../../examples/request-web/bridge/build.rs).
The host imports the bridge macro. Both paths still refer to the parent
application. For callbacks, list imports and capabilities exactly as in
[the literal form](#add-a-module) and grant capabilities at runtime.

The build script selects a direct, package-relative UTF-8 `.spx` file up
to 16 MiB. Parent traversal, symlink components and paths in the macro
are refused. Cargo watches both files. The helper rechecks the module
after SDK generation. A compile-time byte comparison in the consumer
rejects stale generated code even when the Rust tokens are unchanged.
The generated matcher contains the absolute path and source bytes.
Use private, stable inputs and rebuild after moving the package.
The [callback replay](../../scripts/opt3769.sh) changes one byte,
checks for `SPX-INLINE004` from rustc and checks Cargo's new result.

For preview, supply the file directly to the trusted helper. Use
`--source` to print the admitted bytes or `--bindings` to inspect grants.
These options also accept `--diagnostic-json`. Source diagnostics use
SEMAPRAX positions. A file has no corresponding Rust literal position.

```sh
semaprax-inline preview --rust-api --module examples/request-web/requests.spx \
  < examples/request-web/consumer.rs
```

For [cross-client verification](../../examples/mobile-bindings/README.md#include-a-rust-host-in-the-export-check),
use `preview --source --module PATH --expect-export ID`. The ID must be the
sole export and both imports and capabilities must be empty. A selection
mismatch reports `SPX-INLINE002` without any source output. The general
preview forms still accept multiple exports and explicit Rust callbacks.

A missing selection or a file supplied alongside a literal or function
block is an error. Preview never expands `include_str!` or reads a path
from Rust tokens. See the [linked example and proof](../../examples/request-web/README.md#call-the-same-reducer-from-rust).

## Keep unsafe code out of the caller

The [second calculator](../../examples/calculator-rust/inline-safe/src/main.rs)
uses `#![forbid(unsafe_code)]`. The caller imports a macro from a local
Cargo dependency. The SEMAPRAX declaration, Rust callbacks and grants stay
in the application. With the same tool settings, run

```sh
cargo run --locked --offline --manifest-path examples/calculator-rust/inline-safe/Cargo.toml
```

To adapt your own package, create the
[bridge crate](../../examples/calculator-rust/inline-safe/bridge/Cargo.toml)
directly under the package root. Put the `semaprax-inline` build dependency
on that crate. Add `math-bridge = { path = "bridge" }` to the application's
dependencies. Use these two files in the bridge.

```rust
// bridge/build.rs
fn main() {
    semaprax_inline::build_adapter("src/main.rs");
}
```

```rust
// bridge/src/lib.rs
include!(concat!(env!("OUT_DIR"), "/semaprax_inline.rs"));
```

In the application, replace the generated-file include with
`use math_bridge::semaprax;`. Keep the same `semaprax! { ... }` block.
The path passed to `build_adapter` starts at the application root. The
adapter directory, parent manifest and selected source must be direct
entries. The helper rejects symlinks in the selected path and refuses
parent traversal.

Cargo builds the generated SDK and private FFI in the bridge. Its exported
macro matches the checked declaration and imports the SDK under the
requested module name. The caller's unsafe-code lint remains in force.
The bridge and native tools remain trusted dependencies. Keep the bridge
private to this application. Its Rust metadata contains the declaration
tokens for matching, including any closure bodies. A Rust-only edit in the
selected file can rebuild the bridge.

## What Cargo runs

The helper parses a bounded Rust file as data with `syn`. It expands no
application macros and follows no module files. It accepts a direct,
unconditional `semaprax!` block in one of the forms shown here.
Use one native SDK per final executable. This adapter targets the single-source
scalar and owned-data SDKs. It does not support cross-compilation, arbitrary Rust in SEMAPRAX
expressions, multiple native SDKs or Project dependencies.

Cargo build scripts and configured tools are trusted. The helper starts
the explicit local builder with a cleared environment, the native tool
paths, a private temporary directory and platform startup settings where
needed. The builder receives the decoded or lowered SEMAPRAX source over
stdin. The helper selects `owned-utf8 --stdin` for blocks returning
`String`, `owned --stdin` for other owned blocks and
`source --stdin` for scalar and literal blocks.
It produces a fresh SDK below Cargo's `OUT_DIR`. The helper checks
the returned target and emits a Rust macro matching the declaration's
literal tokens. The matcher contains the source in Cargo scratch. Keep
that directory private. With `build`, the consumer compiles the private FFI.
Use [the bridge](#keep-unsafe-code-out-of-the-caller) or the separate
generated SDK crate when the consumer forbids unsafe code.

Cargo tracks the input file, builder and configured tools. Changing Rust
outside the block can also rebuild the SDK. Cargo's normal file freshness
rules and a trusted output directory are assumed. The helper adds no
network fetches. Use locked offline Cargo with dependencies already cached.

Both preview and Cargo drain the builder's stdout and stderr while
sending the module. They require a complete input transfer and successful
exit before publishing anything. `preview --source` and `preview --bindings`
derive their output from the accepted declaration. They drain the SDK
report without storing it. Cargo and `preview --rust-api` still buffer
the complete report.

The helper keeps at most 257 bytes from stderr to distinguish a complete
diagnostic of up to 256 bytes from an oversized one. It drains the rest
without retaining it. This assumes a trusted builder that terminates and
closes its pipes. There is no helper deadline or process-tree supervision.

The helper requires a builder that supports `--diagnostic-json`.
For example, removing the final `2` from the calculator expression reports
`src/main.rs:27:1 (SEMAPRAX 20:1) SPX-P201` at the closing brace.
Positions count lines and Unicode characters from one. Escaped Rust strings
show only the decoded SEMAPRAX position. A failure without a source span
reports its code alone. The helper never echoes the builder's stderr.

| Diagnostic | Action |
| --- | --- |
| `SPX-INLINE001` | Check package-relative input, absolute tool paths, output directory and host target. |
| `SPX-INLINE002` | Check the declaration grammar, one-block rule and parser limits. |
| `SPX-INLINE003` | Check the builder diagnostic, source, selections and toolchain. |
| `SPX-INLINE004` | The Rust invocation differs from the generated matcher. Rebuild the correct input through Cargo. |
| `SPX-INLINE005` | Check the local helper and choose a fresh project directory below a writable parent. |

## Input limits

The host file limit is 17 MiB, with up to 65,536 tokens, 64 levels of
groups and a 512-token limit on unbroken nested syntax runs. The decoded
module limit is 16 MiB. Up to 32 exports, 32 imports and 64 capabilities
can be selected. The native builder applies its own remaining limits.

## Focused replay

Run `bash scripts/opt3510.sh` with the same tools and an absolute
`TMPDIR` on the build volume. The fixture checks the initial result,
a changed result after an edit, malformed source, a missing capability
and recovery in the same target. It also asks rustc to reject an edited
declaration against the old matcher before linking.

The local arm64 macOS checks used the builder from `87bc66812` linked
against the compiler library from `3372a43f3`. The edit sequence returned
42, then 43, two build refusals and 42 after restoration. The stale
matcher check ran separately with the helper at `e74a372cf`. The four
parser tests passed. The host-free example printed 42 after compiling
the corrected Rust return type against the generated SDK with rustc.
No other host target was exercised.

For the separate dependency, run `bash scripts/opt3515.sh` with the same
settings. At `b82cdfd24` the arm64 macOS calculator returned 42, then 43
and finally 42 after restoration. The caller rejected an unsafe function,
the old bridge rejected the edited declaration and removing the capability
stopped the build. Both path checks passed. The direct host-free example
still returned 42. This run used the builder from `4c3228d26` linked
against the compiler library from `36a40f168`.
