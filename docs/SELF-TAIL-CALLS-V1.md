# Self Tail Calls v1

Status: implemented for scalar functions, with focused local interpreter, native C11 and Core Wasm evidence.

Audience: language users, agent authors, and compiler contributors.

A call is limited to 256 nested SPX frames. A **direct self call in tail
position** reuses its frame instead, so it has no depth limit:

```text
fn count(n: i64, acc: i64) -> i64
    requires n >= 0
{
    if n == 0 { acc } else { count(n - 1, acc + 1) }
}
```

## What qualifies

The function must

- take and return only Copy scalars (`i64`, `i32`, `u8`, `usize`, `char`,
  `f32`, `f64`, `bool`), and use no other value type in its body or `requires`;
- have no `ensures` clause, because that runs after the call returns;
- declare no effects.

The call must be the function's whole result: the final value of the body, of an
`if` branch or of a `match` arm in that position, the right side of `&&` or
`||` there, or the operand of `return`.

`1 + f(n - 1)` is not a tail call. Neither is mutual recursion. These, and
every function outside the profile, keep the 256-frame limit. The failure names
the two alternatives: tail position or a [`while` loop](WHILE-LOOPS-V1.md).
`semaprax check <file|project> --lint --frames`
[lists the self calls that keep a frame](LINT-V1.md#self-calls-that-keep-a-frame)
and the reason for each before a deep input fails.

## Meaning

- Arguments are evaluated left to right, and all of them before any parameter
  changes. `fib(n - 1, b, a + b)` works as written.
- `requires` is checked for every call.
- The interpreter charges the same steps as an ordinary call, so its step budget
  still stops an endless recursion. Native C11 and Core Wasm have no step budget:
  an endless self tail call runs forever there, like an endless `while`.
- Metered Agent stages charge one unit for every call.
- An interpreter trace reports the restarted call at the same depth. A
  [call trace](INTERPRETER-V1.md#call-trace) marks it as `tail_call`.
- Canonical source and the semantic graph keep the authored call.

## Functions with a large frame

A native frame lives on the host stack, where 256 calls of a function with
thousands of values would not fit. Such a function counts as several frames, by
the same number on every engine, so the call that ends with
`semaprax.runtime.v1` code 1 does not depend on the engine or the host.

`hir::call_units` estimates the frame from the resolved function: every
parameter, `let`, pattern binding and computed value with its size, not literals
and not reads of scalars. One frame covers 24 KiB of that estimate, and a
function counts as at most 256 frames. Each `let` of an `i64` sum takes 32 bytes
and a call that builds a `string` about 64, so a function below about 750 such
values counts as one frame.

| Function | Frames | Nested calls below `main` |
| --- | --- | --- |
| 500 live `i64` values and their sum | 1 | 255 |
| 1,000 | 2 | 127 |
| 2,000 | 4 | 63 |

The 256 frames are at most 6 MiB of the estimate. A native program therefore
needs a host stack of 8 MiB, the default of a main thread on macOS and Linux. A
library caller on a smaller thread stack, or a Windows program with its 1 MiB
default, must reserve as much. A JavaScript host has its own stack limit and
reports it with its own error.

A Core Wasm module keeps records, variants and call results in its memory. It has
64 KiB for them, or for a program that can need more as much as 256 nested calls
take, up to 8 MiB. The bound is 512 KiB in a program that uses `byte_range`, and
64 KiB remain in a module outside a Web package that has text or bytes. A call
without room there ends with the same `semaprax.runtime.v1` code 1.

## Implementation

`hir::self_tail::sites` alone decides which calls qualify. The advice reads the
same classification through `retained_self_calls`. After call-depth
admission, the interpreter's `call_frame_inner`, the native emitter and both Core
Wasm emitters mark a restart point. A qualifying call assigns the parameters and
jumps there. A failed `requires` therefore keeps its own clause and status, which
a rewrite to a `while` loop in the resolved program could not express.

The [Kernel-0 lowering proof](../proofs/kernel-stack/README.md) models calls
only. It refuses a module that contains a self tail call.
A [separate theorem](../proofs/kernel-stack/README.md#self-tail-calls) proves
for that model that the restart loop and the ordinary call have the same
results. It does not check compiler output. The
[check of a certificate](WASM-KERNEL-RECEIPT-V1.md#assignments-loops-early-exits-prints-and-recursion)
does: it proves that the loop in the bytes of the file does what the authored calls mean.

The owning gates are `language::self_tail_calls` and `useful_data::call_limits`.
