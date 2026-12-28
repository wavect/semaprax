# Call Sugar v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

These spellings normalize to forms the language already had. Canonical text
prints the explicit form.

| Written | Normalized to |
| --- | --- |
| `match name { "a" \| "b" => 1, _ => 0, }` | `if name == "a" \|\| name == "b" { 1 } else { 0 }` |
| `apply(\|x\| x * 3, 5)` | `apply(fn(x: i64) -> i64 { x * 3 }, 5)` |
| `fn next(self) -> i64` in `class Counter` | `fn next(self: Counter) -> i64` |
| `pub fn f() -> i64` | `fn f() -> i64` |

## Text matches

- Every arm but the last is a text literal, optionally joined with `|` and
  followed by `if guard`. The last arm is `_` without a guard.
- A scrutinee that certainly is a `str`, as the item of `for w in words`, is
  compared with `str"a"`. Nothing is copied. Before, it was `SPX-T207`.
- A repeated literal is refused with `SPX-P206`.
- A scrutinee other than a name is evaluated once into a fresh binding.
- Up to 32 arms become a plain `if` chain. More arms without guards are split
  in halves that first compare the texts of the earlier half, so a flat `match`
  does not reach the nesting bound. One `match` compares at most 256 texts; more
  is refused with `SPX-P207`.
- With a guard on any arm the chain is never split, because a guard runs at
  most once. Each arm then takes two of the 128 nesting levels.

## Short closures

- `|x| value` is an argument of a direct call to a function that this file
  declares once, and whose parameter there has a function type. That type
  supplies the parameter and result types.
- Anywhere else the types are unknown and `SPX-P201` names the `fn` form. Write
  the `fn` form when an earlier argument of the same call is a short closure.
- Captures follow the ordinary closure rules.
- A parameter has its type only inside the closure.

## `self` and `pub`

- A bare `self` is the class by value. Write `self: borrow Counter` for another
  mode. Outside a class it is refused.
- `pub` is dropped before a declaration or method. Declarations are reachable
  through their identity, so there is nothing to export.

The owning gates are `language::call_sugar` and `language::flat_chains`.
