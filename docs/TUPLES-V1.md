# Tuples v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence, and Core Wasm evidence for Copy elements.

Audience: language users, agent authors, and compiler contributors.

A tuple groups two to four values without a hand-written record. The parser
normalizes it to an ordinary record named after its element types, and
canonical text prints that record.

| Written | Normalized to |
| --- | --- |
| type `(i64, bool)` | `TupleI64Bool` |
| `(1, true)` | `TupleI64Bool { first: 1, second: true }` |
| `t.0`, `t.1`, `t.2`, `t.3` | `t.first`, `t.second`, `t.third`, `t.fourth` |
| `let (a, b) = pair();` | one hidden `let`, then `let a = ….first;` and `let b = ….second;` |
| `(a, b) = (b, a);` | one hidden `let` per element, then the assignments |
| `for (a, b) in pairs { … }` with `pairs: Vec<(string, i64)>` | `for borrow _if1 in pairs { let a = _if1.first; let b = _if1.second; … }` |

Elements are `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, `bool` and
`string`, and a variant that the file declares without type parameters:
`(Light, i64)`. `(x)` stays a parenthesized expression and `()` keeps its meaning.

## The record

`fmt` declares each used shape once, after the module's own types:

```text
@id("app.main.tuple_i64_bool")
record TupleI64Bool {
    @id("app.main.tuple_i64_bool.first")
    first: i64,
    @id("app.main.tuple_i64_bool.second")
    second: bool,
}
```

A variant is `Of<Name>_` in the name, `TupleOfLight_I64`, and a variant with a
`_` in its name is no element. A tuple of scalars and variants of scalars may be
returned, bound and assigned in a loop as a tuple of scalars is; no vector holds
one (`SPX-T281`), and one that also holds a `string` stays outside loops
(`SPX-T252`).

A `Vec`, `Map`, `Set` or `Option` of these elements is an element too (#3055),
at most three levels deep. Its part of the name is `In<Name><count>_` and then
the parts of its type arguments: `(i64, Vec<Option<i64>>)` is
`TupleI64InVec1_InOption1_I64`, and `(Vec<i64>, Map<string, i64>)` is
`TupleInVec1_I64InMap2_StringI64`. The record of the tuple holds what a declared
record of the same fields holds, and the checks of that record apply.
`let (value, memo) = fib(n, memo);` moves the list out of the tuple once, and
each name has its type, so `memo[i]` and `memo.len()` read it. A literal shows
such an element by a name whose declaration spells the type: `(n, memo)`.

The identities consist of the module name and the element types, so they do not
depend on order or position. If the module already declares this record or
imports a type under this name, the tuple means that type and nothing is added.
A different type with that name is refused with `SPX-P106`.

The record belongs to its module. Where a module of a Project imports a function
whose signature shows a tuple, `semaprax fmt` on the Project lets the first of
the modules, in the order of their imports, declare the record, and the others
import it. It also replaces a record that `fmt` declared there before. A tuple in
the field of a shared record, one with a variant, and a record that has another
name or identity than the generated one are not joined: import them by hand.
A module that imports the record under its own name,
`use type @id("app.main.tuple_i64_bool") from app.main as TupleI64Bool;`,
means the imported type by `(i64, bool)`. Signatures follow the rules for
records: the default Project profile admits only Copy scalars at function
boundaries and refuses a function that returns a tuple with `SPX-G174`, as it
refuses one that returns a record. Tuples inside functions work there.

## Where the type comes from

A literal takes its type from its elements when the source shows them:
literals, arithmetic, and names and functions this file declares. Otherwise it
takes the declared type of a `let` or the function result. Without either it is
refused with `SPX-P106`; write `let t: (i64, i64) = (…);`.

Destructuring names every element, and `_` skips one. It also needs a visible
type, because a wrong count must not drop a value silently:
`let (a, b): (i64, i64) = value;` supplies it. `fmt` on a Project also reads the
result of an imported function: `let (a, b) = pair();`.

A binding can match groups of names with groups of literal elements, as in
`let (a, (b, c)) = (1, (2, 3));`. Each group has two to four entries and can
nest up to three levels below the outer group. Every leaf, including a skipped
one, is evaluated once in left-to-right order before any name is bound.
Canonical text stages those leaves as locals. No nested tuple type is needed.
A missing group reports `SPX-P105` and a count mismatch reports `SPX-P106`.

A loop over a vector of tuples names two to four elements. Each row is lent, so a
`string` element is a `str`. `let (a, b) = pairs[i];` reads one row of Copy scalars.
`pairs[i].0` reads one element of any row, a `string` as a `str`, as
[fields of a row](LIST-SYNTAX-V1.md#fields-of-a-row) do.

A `match` or `if let` whose every arm builds the same tuple or record, one that
holds a `string`, becomes that record with a `match` for each field, because an
arm yields no value that owns a text (`SPX-T258`):

```text
match l { Red => ("red", 3), Green => ("green", 2), }
TupleStringI64 { first: match l { Red => "red", Green => "green", },
                 second: match l { Red => 3, Green => 2, } }
```

Only the values of the chosen arm are evaluated, in the order of the fields. The
matched value is a scalar, or an `Option`, `Result` or variant of scalars; a
computed one gets a name first. A field is a scalar, a `string` or such a variant.
An arm with a guard or a statement keeps `SPX-T258`. `let (name, n) = match …;`
needs no type.

`return (a, b);` returns a tuple, and `return (x);` returns `x`. Only a file that
introduces the name `return` itself keeps reading this as a call.

## Evaluation and ownership

The value is evaluated once, elements left to right, before any name is bound
or assigned. A name of the list is therefore not in scope in the value, and a
swap reads both old values. Taking a `string` element moves it out of the
tuple; taking it twice reports `SPX-O109`. A loop may follow, and the taken
text may be its source: `let (name, n) = split(line); for ch in name { … }`.

An assignment releases the old text of a `string` name, so the name must still
own it. Where a value of the list is such a name, or joins one with `+`, the
parser reads it through a copy: `(a, b) = (b, a);` over strings prints
`let _if1 = string_from_str(string_as_str(b));`. Other uses that move the name,
such as passing it to a function, report `SPX-O101`.

## Names for a list

`let (a, b) = line.split(",");` and `let [a, b] = values;` name the elements of a
vector whose element type the source shows. A `Vec` has as many elements as it has
at run time, so the count is checked there:

```text
let _if1: Vec<string> = string_split(line, ",");
let _if2 = list_fits_names(vec_len<string>(_if1), 2usize);
let a = vec_str_at(_if1, 0usize);
let b = vec_str_at(_if1, 1usize);
```

`list_fits_names(elements, names)` is a
[provided function](TEXT-TOOLKIT-V1.md#split-and-lines) that `requires` both to be
equal. Another count fails with `semaprax.contract.v1` code 1 before any name is
bound, and `semaprax run` prints both numbers (`elements = 3usize, names =
2usize`). A program that may see another count tests `parts.len()` first.

`(…)` takes two to four names and `[…]` one to sixteen; `_` skips an element. A
text is a `str`, and an owned copy with `mut a`. A named list is read in place and
stays usable. `[a, b]` of a tuple or of a value whose type the source does not
show, a rest pattern, a `Vec<Bytes>` and the assignment `(a, b) = list;` stay
`SPX-P106`. `let (a, b)` of a list was `SPX-P106` before.

## `match` over several values

```text
match (half(n), kind) { (Some(x), 1) => x, (None, _) => 7, _ => 8, }

let _if1 = half(n);
let _if2 = match _if1 { Some(_) => true, None => false, };
let _if4: i64 = match _if1 { Some(_if3) => _if3, None => 0, };
if _if2 && kind == 1 { let x: i64 = _if4; x } else { if !_if2 { 7 } else { 8 } }
```

- No tuple is built. The values are read once, from left to right, the rows are
  tried in order, and each body stands once.
- A pattern in a row is a literal, several with `|`, a range, a text, a name,
  `_`, or a case of an `Option`, a `Result` or a variant of the file. A name takes
  a scalar or a `string`, also out of an `Option` or a `Result` whose type the
  source shows; a text moves into the one body that runs. `if` after a row is its
  guard. `(None, 1) | (Some(_), 2)` joins rows that name nothing.
- The rows cover every combination: a missing one is reported by name, and so is
  a row that is never reached (`SPX-P206`).
- `match` one value at a time for a text in a variant of the file and for a text in
  both cases of one `Result`.
- A pattern inside a pattern is one for the value that the case holds
  (`PATTERN-SUGAR-V1.md`).

## Prove the order of a result

Save this as `reverse.spx` to check a pair whose elements change positions.

```spx
module pairs;
@id("pairs.reverse")
fn reverse(t: (i64, bool)) -> (bool, i64)
    ensures result.0 == t.1
    ensures result.1 == t.0
{
    let (a, b) = t;
    (b, a)
}
@id("app.main")
fn main() -> i64 { 0 }
```

With the [local solver](../scripts/graph_review/VERIFY-CONTRACTS.md#use-the-compiler-command)
configured, run

```sh
semaprax verify --contracts reverse.spx --solver "$PYTHON" --scratch "$TMPDIR" --exercise --strict-coverage --full
```

The proof checks both projections for all admitted inputs. The exercise
runs concrete examples separately. This profile covers pure unary functions
in standalone modules with a scalar or tuple input and a tuple result.
Use two to four `i64`, `i32`, `u8`, `usize`, `bool`, `char`, `f32` or `f64`
elements. Floats follow IEEE-754 comparison, and receipts keep the sign of zero;
see the [float limits](../scripts/graph_review/VERIFY-CONTRACTS.md#float-tuple-fields).
A scalar input must be `i64` or `bool`. The tuple must have its canonical
record and field identities. Recursive tuple results, owned elements and
result uniqueness checks fall outside this proof profile.

## Outside this profile

Nested tuples, a tuple inside a `Vec` of a tuple, `Result`, `Bytes` and other element
types, a tuple pattern over a named tuple, equality of
whole tuples, and `Option` or `Result` of a tuple stay refused, the last two as
for every record. Declare a record with named fields for these shapes.

Generic records were not used, neither in the prelude nor per module: generic
Copy records admit only `i64` and `bool` arguments and are closed in loops.

The owning gate is `language::tuples`.
