# Vec Pop v1

Status: Implemented under prelude contract `semaprax.prelude.v21`.

Audience: Language users, compiler contributors and runtime implementers.

`vec_pop<T>(v)` takes a vector and returns it without its last element. A stack
is a `Vec<T>` with `push` and `pop`:

```semaprax
module app.stack;

@id("app.main")
fn main() -> i64
{
    let mut stack: Vec<i64> = [];
    stack.push(3);
    stack.push(4);
    let right = stack.pop();
    let left = stack.pop();
    left - right
}
```

| Written, with `let mut v` of a spelled type | Meaning |
| --- | --- |
| `v.pop();` | `v = vec_pop<T>(v);` |
| `let x = v.pop();`, `x = v.pop();` | the read of the last element, then `v = vec_pop<T>(v);` |
| `v.pop()` where any other value stands | `{ let _p = …; v = vec_pop<T>(v); _p }` with the read of the last element |
| `v.pop().unwrap()` | `v.pop()` |
| `match v.pop() { Some(x) => a, None => b }`, `if let`, `while let`, `let … else`, `v.pop().unwrap_or(b)` | `if vec_len<T>(v) != 0usize { let x = …; v = vec_pop<T>(v); a } else { b }` |
| `v.last()` | `vec_get<T>(v, vec_len<T>(v) - 1usize)`; for a text the view `vec_str_at(v, …)` |
| `v.first()` | `vec_get<T>(v, 0usize)`, which `fmt` prints as `v[0]`; an empty vector fails |

The read of `let x = v.pop();` is `vec_get<T>` for Copy scalars and Copy
records. A text, a row that owns one and a row of a table are read with
`vec_clone_at<T>`, so `x` is an owned copy and the element in the vector is
dropped. An operation has one result, and no type carries a vector and an owned
element together.

## Rules

- `T` is a Copy scalar, `string`, `Vec<S>` of a Copy scalar, or a record that a
  vector holds. `Vec<Bytes>` is refused; its elements leave with
  `vec_into_iter<Bytes>`.
- The last element is dropped exactly once with everything it owns. The capacity
  stays, so a push after a pop never needs room.
- `vec_pop` of an empty vector fails with `semaprax.vec.v1` code 2, as an index
  outside the length does, and does not take the vector. `v.last()` and
  `let x = v.pop();` fail before that, in `vec_len<T>(v) - 1usize`, with
  `semaprax.arithmetic.v1` code 2. The codes are the same on the interpreter,
  native C11 and Core Wasm. Compare `v.len()` with `0usize` first.
- It is admitted in a loop, on the vector that the loop does not traverse.
- `v.pop()` is the element. Only beside `Some` and `None`, and with `unwrap_or`,
  does an empty vector mean `None`; no `Option` is built. `unwrap_or` takes a
  literal, or for a scalar a name.
- Operands pop from left to right, and the right side of `&&` pops only when it
  runs. `w.push(v.pop());`, `w[i] = v.pop();` and `s += v.pop();` pop before the
  call that takes `w` or `s`.
- `fmt` prints the explicit form.

Programs that use `vec_pop` select prelude contract `semaprax.prelude.v21`. Core
Wasm imports `spx_vec_pop_v1(handle, tag, count)` for them, which takes `count`
words off a vector of scalars or Copy rows, or one owned element, and gives 0
where there are fewer. A Web package pops the vectors of its own memory without
that call. Every other program keeps its earlier contract, runtime text and
imports.

The owning gate is `language::vec_pop`.
