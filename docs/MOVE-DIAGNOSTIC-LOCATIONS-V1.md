# Move diagnostic locations v1

Status: local focused tests. Ownership semantics are unchanged.

Audience: language users, tool authors and compiler contributors.

The five new [inferred-place tests](../tests/language/ownership_control_flow.rs)
passed alongside three existing transfer tests. The
[positive example](../tests/language/printing_web/inferred_place.rs) moved
both payloads through an unannotated local and returned 82 on the interpreter,
native C and WebAssembly. The graph showed the new root and each nested
field path. This covers diagnostic locations in #3986.

A refused use of a moved value reports the use as its span. It also reports the
transfer that took the value as a related location, in human output and in the
additive `related` member of a JSON row.

| Code | Refusal | Label of the related location |
|---|---|---|
| `SPX-O101` | The whole value was moved | `` `value` was moved here `` |
| `SPX-O107` | The whole value was moved on some paths | `` `value` is moved here on one path `` |
| `SPX-O109` | A field of a record was moved, at any depth | `` `value.left.payload` was moved here `` |
| `SPX-O110` | A field was moved on some paths | `` `value.left.payload` is moved here on one path `` |

The location is the first transfer that reaches the refused use. If another
alternative of the same `if` or `match` also moves an overlapping place, its
first transfer is reported too. Transfers on an alternative that excludes the
use, on one that leaves with `return`, `break` or `continue`, or before an
assignment that gives the name a new value are not reported.

`src/verify/transfers.rs` computes these locations after verification. It does
not decide whether a program is valid, and it changes no diagnostic code,
message, span, cleanup plan or graph field.

## Recognized transfers

- an argument for an `own` parameter of a function in the same program
- the value of a `let`, an assignment, a `return`, `?` or a `yield`
- a field of a constructed record or variant, and the base and the fields of a
  record update
- the operand of `match own` and of `for own`
- the result of a block, `if` or `match` in one of these positions

## Limits

- Arguments of compiler operations (such as `string_concat`), imported
  functions and method calls are not recognized. `SPX-O101` then names the last
  use of the name, as before; the other codes show no related location.
- A partial move is reported only when the type of the root is known: from a
  parameter, an annotation, a record literal, a call of a function without
  type parameters, or an immutable `let` that moves an `own` parameter or a
  field of one (`let held = packet;`, `let held = packet.left;`). Every record
  on the path must be declared in the program.
- Such a `let` shows no location when the function binds the name of the
  parameter before the initializer, even in an earlier scope. This
  inference excludes `let mut` and aliases of other locals.
- Bodies of class methods and closures, loop transfers and ambiguous shadowed
  names show no inferred transfer location. Analysis is bounded to 32
  ownership diagnostics, 4096 expressions and 256 control-flow arms per diagnostic.
- A related location on the line of the refused use is not shown. This is the
  general rule for related locations.
- The ownership rules are unchanged. Moves in loops, reinitialization of moved
  fields, graph exposure of ownership states, and cleanup traces across the
  targets remain open in #3986.

## Regression

`tests/language/ownership_control_flow.rs`:

```sh
cargo test --locked -p semaprax --test language ownership_control_flow
```
