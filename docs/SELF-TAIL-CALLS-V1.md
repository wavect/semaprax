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

## Meaning

- Arguments are evaluated left to right, and all of them before any parameter
  changes. `fib(n - 1, b, a + b)` works as written.
- `requires` is checked for every call.
- The interpreter charges the same steps as an ordinary call, so its step budget
  still stops an endless recursion. Native C11 and Core Wasm have no step budget:
  an endless self tail call runs forever there, like an endless `while`.
- Metered Agent stages charge one unit for every call.
- An interpreter trace reports the restarted call at the same depth.
- Canonical source and the semantic graph keep the authored call.

## Implementation

`hir::self_tail::sites` alone decides which calls qualify. After call-depth
admission, the interpreter's `call_frame_inner`, the native emitter and both Core
Wasm emitters mark a restart point. A qualifying call assigns the parameters and
jumps there. A failed `requires` therefore keeps its own clause and status, which
a rewrite to a `while` loop in the resolved program could not express.

The [Kernel-0 lowering proof](../proofs/kernel-stack/README.md) models calls
only. It refuses a module that contains a self tail call.
A [separate theorem](../proofs/kernel-stack/README.md#self-tail-calls) proves
for that model that the restart loop and the ordinary call have the same
results. It does not check compiler output.

The owning gate is `language::self_tail_calls`.
