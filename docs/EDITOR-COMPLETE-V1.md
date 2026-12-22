# Checked completion of a missing argument

Status: Editor guide.

Audience: editor and language server developers.

Use `semaprax editor-buffer complete <offset> <max-bytes>` while editing a
direct call to a local function or class method. Supply the entire unsaved UTF-8 module
on stdin. The zero-based byte offset is the insertion point. The compiler
returns the signature, active parameter and example insertions that pass
the normal source and HIR checks in this buffer. It neither runs the
program nor edits source.

For example, the following input lacks both the second argument and the
closing parenthesis. The shell computes the byte offset immediately after
the space following the comma.

```sh
prefix='module demo;
@id("calc.add") fn add(left: i64, right: i64) -> i64 { left + right }
@id("app.main") fn main() -> i64 { add(1, '
offset=$(printf %s "$prefix" | wc -c | tr -d '[:space:]')
printf '%s}\n' "$prefix" | semaprax editor-buffer complete "$offset" 4096
```

The target is `calc.add`, the active index is 1 and the insertion is
`0)`. The zero illustrates the expected type. It may be the wrong value
for the task or violate a runtime precondition. Treat every option as
an example to inspect before use.

## Supported gaps

| Cursor shown as `▏` | Result |
| --- | --- |
| `add( ▏ }` | Fill both missing scalar parameters and close the call. |
| `add(1, ▏ )` | Fill only the second argument. Keep the existing delimiter and spaces. |
| `add(▏, 7)` | Supply the missing first argument. |
| `add(1, other( ▏ }` | Select the inner call when completing it suffices to admit the whole module. |
| `make().add(1, ▏ }` | Resolve the class returned by `make` and fill the second visible argument of `add`. |
| `super.add(▏, right)` | Select the parent implementation and fill its first visible argument. |
| `pick(First::Re▏)` | Offer matching payload-free cases of `First` when the active parameter expects `First`. |

The argument gap must follow `(` or `,`, with optional trivia, and precede
`)`, `}`, `,` or `;`. An optional qualified prefix must be contiguous and
end at the cursor. Cursors in tokens or line comments are refused. A
comment on a preceding line is allowed. CRLF contributes two bytes.

The [renderer](../src/cli/editor_buffer/complete.rs) temporarily substitutes
a scalar marker at the gap and tries zero through four closing parentheses
in order. The first complete parse locates the active argument by its
exact expression span. This probe cannot establish type correctness.
Every reported option is inserted into the **original** bytes and checked
independently. The resulting HIR must contain the direct call at the same
source start in the selected owner, with the predicted target and arity,
the active argument at its precise span and the predicted variant and
case identities when relevant. An unrelated error can block all options.

The enclosing function or method and local callee must be monomorphic
and have explicit stable IDs of at most 256 bytes. The target has at most
32 visible parameters. Only missing value
parameters can be synthesized. Scalar examples cover `i64`, `i32`,
`u8`, `usize`, `bool`, `char`, `f32` and `f64`. The active parameter can
also name an explicitly identified local monomorphic variant. Its
explicitly identified payload-free cases are considered in source order.
An empty slot considers every eligible case. A prefix filters the set
to matching cases of the expected owner. More than 12 matching cases
refuse the request. Subsequent missing parameters must be scalars.
The operation skips indirect calls and rejects module
imports, host interfaces, agents and session protocols. It provides
no completion for a surplus argument or a second unrelated gap.

## Checked method calls

This example supplies a local receiver. The cursor follows the comma
and space in `c.add(1, `.

```sh
prefix='module demo;
@id("counter") class Counter {
    @id("counter.n") n: i64,
    @id("counter.add") fn add(self: Counter, left: i64, right: i64) -> i64 {
        self.n + left + right
    }
}
@id("app.main") fn main() -> i64 { let c = Counter { n: 1 }; c.add(1, '
offset=$(printf %s "$prefix" | wc -c | tr -d '[:space:]')
printf '%s}\n' "$prefix" | semaprax editor-buffer complete "$offset" 4096
```

The result targets `counter.add` on `counter` and offers `0)`. The
signature lists `left` and `right`. The active index is 1. The checked
call passes `self` before both arguments, so the renderer checks argument
2 in HIR. A receiver expression such as `make().add(1, ` follows the
same rule. The receiver call may share a starting byte with the method.

[Class dispatch](CLASS-INHERITANCE-V1.md) is static. A child override
wins for a child receiver. An inherited call reports the receiver's
declared class before the implicit upcast and the ancestor that declares
the checked method. A binding already typed as the ancestor dispatches
from that declared type. `super` starts at the parent of the enclosing
class. The enclosing class, receiver and declaring class must each be
local, non-generic and have explicit IDs of at most 256 bytes. The
compiler requires a receiver, so `Counter::add(...)` is unsupported.

The parser finds gaps in bodies and contracts. To bound work while
the call is incomplete, the renderer considers up to 32 eligible
declarations of the same name and kind (method or free function).
It checks at most 12 distinct insertions across them. Exceeding either
bound refuses the request. Multiple overrides proposing identical text
cost one check. Only a declaration that generated the insertion and
matches the checked callee can supply a signature. The receiver type,
declaring class, argument and variant cases are checked for each edit.
All returned options must agree on receiver and target. An unknown
receiver or wrong argument cannot fall back to another class or a
same-named free function.

## Reply and replay

Check the exit status first. On success stdout is one LF-terminated
`semaprax.editor-buffer.v1` JSON envelope with `operation` equal to
`complete` and `source_sha256` over the exact submitted bytes. Its
`projection` contains the following fields.

| Field | Meaning |
| --- | --- |
| `schema` | `semaprax.complete.v1` |
| `owner`, `target` | Explicit stable IDs of the enclosing and called functions |
| `dispatch` | Methods only. `method` for an ordinary call or `super` for parent dispatch |
| `receiver`, `declaring_class` | Methods only. Stable IDs of the static receiver class and the class that owns the selected implementation |
| `name`, `parameters`, `result` | Target name, ordered entries with `name`, `type` and `mode`, and displayed result type |
| `active`, `missing` | Zero-based visible parameter index and number of slots filled, excluding the implicit receiver |
| `call_start` | Start byte of the selected call |
| `start`, `end` | Identical original byte offsets for a zero-width insertion |
| `options` | Nonempty list of checked alternatives |

Each option has `text`, `candidate_sha256` and nullable `variant` and
`case` IDs. To replay it, verify the live bytes against `source_sha256`,
insert exactly one option's `text` at `start`, then verify the resulting
bytes against `candidate_sha256`. Digests use `sha256:` followed by
lowercase hex. They grant no authority. A client should discard stale
results and run its usual checks on any edited example.

Input, probes and each candidate are limited to 256 KiB. The decimal
response budget covers the complete envelope and final LF. Bad argument
counts, nondecimal numbers or a budget outside 1–16,777,216 exit 2.
Invalid UTF-8 or byte positions, unsupported source, absence of an
admitted option or insufficient reply space exit 1. Neither refusal
emits partial JSON. The [CLI regressions](../tests/projections/editor_buffer/complete.rs)
reconstruct each offered candidate and verify its checked call. For
complete source see [range hints](EDITOR-HINTS-V1.md).
