# Method Calls v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence; Core Wasm evidence covers the text methods.

Audience: language users, agent authors, and compiler contributors.

Text and vectors have no methods of their own. These spellings normalize in the
parser to compiler-owned functions. Canonical text prints the function.

| Written | Normalized to |
| --- | --- |
| `s.is_empty()` | `string_is_empty(s)` |
| `s.contains(x)`, `s.starts_with(x)` | `string_contains(s, x)`, `string_starts_with(s, x)` |
| `s.as_str()` on a name | `string_as_str(s)` |
| `s.to_string()` on a name | `string_from_str(string_as_str(s))` |
| `"abc".to_string()`, `make().to_string()` | the value itself, already an owned `string` |
| `t.is_empty()`, `t.contains(x)`, `t.starts_with(x)` | `str_is_empty(t)`, `str_contains(t, x)`, `str_starts_with(t, x)` |
| `t.to_string()` | `string_from_str(t)` |
| `s.split(x)`, `s.lines()` on a `string` or `str` | `string_split(s, x)`, `string_lines(s)`, the [provided functions](TEXT-TOOLKIT-V1.md#split-and-lines) |
| `s.words()`, `s.split_whitespace()`, `s.count(x)` on a `string` or `str` | `string_words(s)`, `string_count(s, x)`, [likewise](TEXT-TOOLKIT-V1.md#words-and-occurrences) |
| `s.scalar_at(i)`, `s.byte_offset(i)`, `s.find_scalar(c, i)` on a `string` or `str` | `string_scalar_at(s, i)`, `string_byte_offset(s, i)`, `string_find_scalar(s, c, i)` at [Unicode scalar positions](TEXT-TOOLKIT-V1.md#unicode-scalar-positions) |
| `s.substring(start, end)`, `s.char_at_or(index, fallback)` on a `string` or `str` | `string_substring(s, start, end)`, `string_char_at_or(s, index, fallback)`; scalar ordinals, returning owned strings. Arguments evaluate left to right. See [Unicode scalar positions](TEXT-TOOLKIT-V1.md#unicode-scalar-positions) |
| `s.ends_with(x)` on a `string` or `str` | `string_ends_with(s, x)`, a [provided function](TEXT-TOOLKIT-V1.md#more-provided-functions) |
| `s.trim_chars(x)`, `s.trim_start(x)`, `s.trim_end(x)`, `s.chars()` | `string_trim_chars(s, x)` and so on, likewise |
| `s.strip_prefix(x)`, `s.strip_suffix(x)` on a `string` or `str` | `string_strip_prefix(s, x)`, `string_strip_suffix(s, x)` remove one matching literal; both inputs are borrowed and the result is owned |
| `for c in s.chars()` | `for c in s` |
| `v.join(x)` on a named `Vec<string>` | `string_join(v, x)`, likewise |
| `v.index_of(x)`, `v.contains(x)` for `i64`, `f64`, `char` or `string` | `vec_index_of_i64(v, x)`, `vec_index_of_i64(v, x) >= 0`, by element type, likewise |
| `v.sum()` for `i64` or `f64` | `vec_sum_i64(v)`, by element type, likewise |
| `v.mean()`, `v.median()`, `v.quantile(q)`, `v.variance()`, `v.stddev()` for `f64`; `v.min()`, `v.max()` for `i64` or `f64` | `vec_mean_f64(v)` and so on, the [statistics](NUMERIC-FUNCTIONS-V1.md#statistics-of-a-vector) |
| `[3, 1].contains(3)`, `[4, 5].len()`: `len`, `is_empty`, `contains`, `index_of`, `sum`, `min`, `max` of a list written in place | `{ let _if1 = [3, 1]; vec_index_of_i64(_if1, 3) >= 0 }`: the list is made once under a name |
| `row.scores.contains(x)`, `.index_of(x)`, `.sum()`, `.min()`, `.max()` of a list in a field of a record of the file | `vec_sum_i64(row.scores)`: the function borrows the field |
| `v.iter().sum()`, `.contains(x)`, `.index_of(x)`; `v.iter().count()`; also after `into_iter()`, `copied()`, `cloned()` | as without `iter()`; `vec_len<T>(v)` |
| `v.iter().max()`, `v.iter().min()` | `if vec_len<i64>(v) == 0usize { Option<i64>::None {} } else { Option<i64>::Some { value: vec_max_i64(v) } }`: an `Option`, so `.unwrap_or(0)` and `.is_none()` read it; `v.max()` requires an element and gives it |
| `v.clone()` of scalars or texts | `vec_copied_i64(v)`, by element type, likewise; `v` keeps its elements |
| `v.reverse()` as a value | `vec_reverse<T>(v)`, for texts `vec_reverse_string(v)`, likewise; it takes `v` |
| `s.repeat(n)` on a `string` or `str` | `string_repeat(s, n)`, likewise; `n` is an `i64` or a `usize` |
| `s.push(c);` for a `char`, `s.push_str(t);` | `s += c;`, `s += t;` ([String Plus](STRING-PLUS-V1.md)) |
| `n.to_string()` for `i64`, `usize`, `char` and `f64` | `string_from_i64(n)`, `string_from_usize(n)`, `string_from_char(n)`, `string_from_f64(n)` |
| `v.clear();` | `v = vec_clear<T>(v);` |
| `v.sort_by("n:desc");` for a flat record | `v = vec_sort_by<T>(v, "n:desc");` |
| `v.sort();` for Copy scalars and texts | `v = vec_sort<T>(v);`, for texts `v = vec_sort_owned<string>(v);` |
| `vec_sort<string>(v)`, `vec_sort(v)` for a list of texts | `vec_sort_owned<string>(v)` |
| `s.replace(a, b)`, also `replace_all`, `replaceAll`, on a `string` or `str` | `string_replace(s, a, b)`, a [provided function](TEXT-TOOLKIT-V1.md#replace-and-character-classes) |
| `c.is_digit()`, `c.is_alpha()`, `c.is_alnum()`, `c.is_whitespace()`, `c.is_upper()`, `c.is_lower()` on a `char` literal, a name declared `char` or the item of `for c in text` | `char_is_digit(c)` and its five siblings, likewise; `is_ascii_digit`, `isdigit`, `is_alphabetic`, `isalpha`, `isspace` and their kin mean the same |
| `v.len()` | `vec_len<T>(v)`, a `usize` |
| `v.is_empty()` | `vec_len<T>(v) == 0usize` |
| `v.last()` for Copy elements and texts | `vec_get<T>(v, vec_len<T>(v) - 1usize)`, for a text the view `vec_str_at(v, …)` |
| `v.pop();`, `let x = v.pop();`, `x = v.pop();` | `v = vec_pop<T>(v);`, after the read of the last element; anywhere else a value that does the same ([rule](VEC-POP-V1.md)) |
| `v.push(x);` | `v = vec_push<T>(v, x);`, after a reserve when `v` is full (see "Push grows") |
| `m.len()` | `map_len<K, V>(m)`, a `usize` |
| `m.get(k)`, `m.get_or(k, d)`, `m.contains_key(k)`, `m.is_empty()`, `m.insert(k, x);`, `m.remove(k);` | see [Map Syntax](MAP-SYNTAX-V1.md) |
| `v.iter()`, `v.enumerate()`, `v.rev()`, `m.keys()`, `m.values()`, `m.items()` in a `for` header | see [Range For](RANGE-FOR-V1.md) |
| `n.abs()`, `n.min(k)`, `n.max(k)`, `n.clamp(a, b)`, `n.pow(k)` | `i64_abs(n)` and so on |
| `x.abs()`, `x.min(y)`, `x.max(y)`, `x.clamp(a, b)`, `x.powi(k)`, `x.powf(y)` or `x.pow(y)`, `x.exp()`, `x.ln()`, `x.log10()`, `x.log2()`, `x.sqrt()`, `x.floor()`, `x.ceil()`, `x.trunc()` | `f64_abs(x)` and so on |
| `x.sin()`, `x.cos()`, `x.tan()`, `x.asin()`, `x.acos()`, `x.atan()`, `y.atan2(x)`, `x.sinh()`, `x.cosh()`, `x.tanh()` | `f64_sin(x)` and so on, see [Angles](NUMERIC-FUNCTIONS-V1.md#angles) |
| `x.hypot(y)`, `x.cbrt()`, `x.round_to(k)`, `x.to_degrees()`, `x.to_radians()` | `f64_hypot(x, y)`, `f64_degrees(x)` and so on, see [Constants, roots and rounding](NUMERIC-FUNCTIONS-V1.md#constants-roots-and-rounding) |
| `n.gcd(k)`, `n.lcm(k)` | `i64_gcd(n, k)`, `i64_lcm(n, k)` |

The methods of a `Json` are in [JSON Value v1](JSON-VALUE-V1.md).

Here `s` is a `string`, `t` a `str`, `v` a `Vec<T>`, `m` a `Map<K, V>`, `n` an
`i64` and `x` an `f64` whose type the source shows. The functions of numbers are
in [Numeric Functions](NUMERIC-FUNCTIONS-V1.md).

A method that is not rewritten is `SPX-T203`. For the common spellings on
text, vectors and maps (`split`, `lines`, `sort_by`, `contains`, `get`,
`insert`, `keys` and their synonyms) the help line names the form to write.

```semaprax
module app.methods;

@id("app.main")
fn main() -> i64
{
    let word = "banana";
    let mut found = vec_with_capacity<i64>(3usize);
    for i in 0..3 {
        if word.contains("nan") && !word.is_empty() {
            found.push(i * 10);
        }
    }
    if found.len() == 3usize { found[2] } else { 0 }
}
```

This returns `20`.

## Functions of other languages

| Written | Meaning |
| --- | --- |
| `max(a, b)`, `min(a, b)`, also with more arguments | `a.max(b)`, `a.min(b)`, then the next argument |
| `abs(x)` | `x.abs()` |
| `max(v)`, `min(v)`, `sum(v)` on a named vector | `v.max()`, `v.min()`, `v.sum()` |
| `len(v)` on a named vector or map | `v.len()` |
| `str(n)` | `n.to_string()` |

The source shows the type of the arguments; otherwise the call stays `SPX-T203`. A
function or a name of the file with that word keeps its own meaning, also one that
`use function … as max;` brings in. `len(s)` of a text stays
refused, because languages differ in what they count.

## When a receiver is known

The parser uses only what the source declares, by the rules of
[String Plus v1](STRING-PLUS-V1.md#when-it-applies) and
[List Syntax v1](LIST-SYNTAX-V1.md#when-an-element-type-is-known): a parameter
or local with that type in scope, and for text also a literal or a call that
returns it. Contracts and record `requires` clauses know their parameters,
fields and `result`. A vector must be a name, because its functions borrow one;
`len`, `is_empty` and `join` also read [a vector in a
field](LIST-SYNTAX-V1.md#a-vector-in-a-field).

Any other receiver keeps `SPX-T203`, including a field such as `user.name` and
the result of an imported function; bind it with a declared type first. A class
method with the same name is always the method of the class.

## Ownership

Reading methods never consume a name. When one side of `contains` or
`starts_with` is a `string` and the other a `str`, the named `string` is lent
through `string_as_str`. A literal or other owned value beside a `str` receiver
is first bound to a generated name inside a block. Both sides are otherwise
evaluated left to right, exactly as call arguments.

Each engine admits a method where it admits the function. The Core Wasm text
profile has the `string_*` functions and refuses `str_contains`,
`str_starts_with` and `str_is_empty`; it has no vectors. A generated Web package
admits the vector methods.

`v.push(x);` is a statement and needs `let mut v` or a parameter `v: own Vec<T>`. When `x` reads `v`, as in
`v.push(v[0]);`, the parser binds the value once before reserving room and
pushing it. A borrowed text element is copied. Passing the list to a function
that consumes it still leaves no list to update. An explicit `vec_push` call
continues to take its vector before evaluating the other operands. A push
may run on one path only, as in `if hot { v.push(x); }`, inside or
outside a [loop](VEC-LOOP-RENEWAL-V1.md#updates-on-one-path-outside-loops).

## Push grows

A list literal has room for its elements only, and `vec_with_capacity<T>(n)`
for `n`. The function `vec_push` fails with `semaprax.vec.v1` code 1 when the
room is used up. The statement `v.push(x);` reserves room first when the vector
is full, so this prints the same on the interpreter, native C11 and the web
package:

```text
let mut squares: Vec<i64> = [];
for i in 0..100 {
    squares.push(i * i);
}
```

The statement means, with three names that the file does not use:

```text
let done = {
    let full = if vec_len<T>(v) == vec_capacity<T>(v) {
        let n = vec_len<T>(v);
        v = vec_reserve_exact<T>(v, if n < 8388608usize { n + 1usize } else { 16777216usize - n });
        0
    } else {
        0
    };
    v = vec_push<T>(v, x);
    0
};
```

A full vector of `n` elements gets room for `2n + 1`, so any number of pushes
copies each element fewer than two times on average. The two numbers are for a
vector of scalars, which [holds](OWNED-BOUNDED-VEC-V1.md#how-much-a-vector-holds)
16777216: from half of it on the reserve asks for the limit itself, and the push
after the last element fails with `semaprax.vec.v1` code 1. A `string` has
1048576, a `Vec<T>` 8192, and a record what its fields leave. `fmt` prints the statement in this
explicit form.

| Element of `v` | Reserve |
| --- | --- |
| a Copy scalar (`i64`, `i32`, `u8`, `usize`, `f64`, `f32`, `bool`, `char`) | `vec_reserve_exact<T>` |
| a record of this file whose fields are Copy scalars | `vec_reserve_exact<T>` |
| `string`, or a record of this file whose fields are Copy scalars and `string` | `vec_reserve_owned<T>` |
| `Vec<T>` of a Copy scalar, or a record of this file with such a field | `vec_reserve_owned<T>` |
| a tuple of scalars and `string`, where `v` was a list literal and the file reserves for no such tuple | as for a record |
| anything else (`Bytes`, a record declared in another file) | none: the statement is `v = vec_push<T>(v, x);` |

`v` grows only where the nearest `let` of the name is a `let mut`; any other
push is the plain assignment and is refused once (`SPX-U101`). A push in a
function that took the vector with `own` grows the same way,
`fn add(v: own Vec<i64>, x: i64) -> Vec<i64> { v.push(x); v }`, because
[assigning a parameter](DECLARATION-SUGAR-V1.md#assigning-to-a-parameter) means
`let mut out = v;` and `out` in the rest of the body. A vector field of a record that
a `let mut` or an `own` parameter holds changes by the same statements
([a record that changes](LIST-SYNTAX-V1.md#a-record-that-changes)).

### A push that is certain to fail

`check` refuses with `SPX-T281` a `vec_push` onto a list literal, as in
`vec_push<i64>([1], 2)`, and onto a name that is bound once, by `let` to a list
literal, and assigned only by `name = vec_push<T>(name, x);`.
Nothing gives that vector room, so the first push that runs fails. This is the
function form on any element, and `v.push(x);` on an element without a reserve.
A function of the module that hands an `own` parameter to `vec_push` on every path
is such a push where it is called:

```text
fn add(v: own Vec<i64>, x: i64) -> Vec<i64> { vec_push<i64>(v, x) }

let none: Vec<i64> = [];
let one = add(none, 1);      // SPX-T281
```

A push on one path only is left to the run, where it fails with
`semaprax.vec.v1` code 1, because the call may be right.

The help names `v.push(x);` for a Copy scalar or `string` element and
otherwise the declaration `let mut v: Vec<T> = vec_with_capacity<T>(64usize);`,
which is right for a record of this file and of another one. A name that is also
reserved, cleared, replaced or bound a second time is not refused.

## Functions of a class

```text
class Counter { n: i64, fn from(n: i64) -> Self { Self { n: n } } }
Counter::from(3)

class Counter { n: i64, }
fn Counter_from(n: i64) -> Counter { Counter { n: n } }
Counter_from(3)
```

- A function of a class without `self` that the file calls through the name of the
  class is a function of the file behind the class. It keeps its `@id`. One that is
  not called so stays in the class.
- `Self` in a function of a class is the class: a type, `Self { n: 0 }` and
  `Self::new()`.
- A class with type parameters, a function that a class inherits, a class of
  another file and a file that already has the name `Counter_from` keep
  `SPX-P202`, whose help gives the form. So does a method with `self`.

The gate is `language::class_functions`.

## Objects that change

An object is a value that one name owns: a method that changes `self` changes the
object under the name it is called on, the same on every engine, and a call whose
change would be lost is refused.

```text
class Cache {
    n: i64, items: Vec<i64>,
    fn put(self, x: i64) { self.items.push(x); self.n += 1; }
    fn size(self) -> i64 { self.n }
}
let mut cache = Cache { n: 0, items: [] };
cache.put(4);
cache.size()
```

`self`, `mut self`, `&self` and `&mut self` mean the same; the body decides. `fmt`
prints what runs: a record and functions, with the body of `put` at its call.

```text
record Cache { n: i64, items: Vec<i64>, }
fn Cache_size(n: i64) -> i64 { n }
let mut cache = Cache { n: 0, items: [] };
cache.items.push(4);
cache.n += 1;
Cache_size(cache.n)
```

In a non-generic class of scalar fields outside an inheritance chain,
an explicit `self: Counter` remains an immutable parameter. An assignment
such as `self.n = self.n + 1` then reports `SPX-U107`. To change the caller's
object, write `fn bump(self)` and call it on a mutable binding such as
`let mut c = Counter { n: 0 };`.
Changing the caller binding alone leaves the typed parameter immutable.

- This holds for a class that owns a `string`, `Vec`, `Map` or `Set`, itself or in
  a member, for one with a method that assigns to `self`, and for `impl Name { … }`
  of a `struct` or `record`. Every other class stays as it was.
- `let b = a;` of an object that owns nothing copies it. One that owns data moves.
- Arguments are evaluated left to right. In `dst.capture(c, c.next())`, the
  first argument keeps the Copy value of `c` from before `next` changes it.
  That also holds for a scalar spelled `int`, a tuple of scalars and a
  non-owning variant passed directly or in a record. A borrowed collection
  stays with its caller.
- A method that changes `self` and returns it chains: `b.add(x).add(y);` changes
  `b`, and so does `b = b.add(x);`. `let c = b.add(x);` gives `b` away.
- A method that changes `self` may give a value: `let x = stack.take();`, and
  `while let Some(x) = stack.pop() { … }`. Where it is called no function of it stays;
  one that nothing calls is a function, so that its body is checked.

Refused with `SPX-P106` and the form to write: a change of a value without a name,
of a name without `mut`, of a row that a loop lends and of a parameter that is a
copy; `c = b.add(x)` where `b` is used again; and, in a method that changes `self`,
a call of itself, `?`, `requires`, `ensures` and a `return` inside a loop. A class
with a parent, one that is a parent, one with type parameters and an explicit
`self: Class` in a class that owns nothing keep an immutable `self` (`SPX-U107`).

## Names that stay refused

A method that other languages define differently would be accepted with a
silently different meaning. These keep `SPX-T203`, and the help names each
function.

| Written | Why | Write |
| --- | --- | --- |
| `s.len()` on text | bytes in Rust, characters in Python, UTF-16 units in JavaScript | `string_len(s)` or `str_len_bytes(t)` for UTF-8 bytes, `string_len_chars(s)` for characters |
| `s.find(x)` | an `Option`, a character index or a byte offset | `string_find(s, x, 0)`, a byte offset or `-1` |
| `s.trim()` | other languages also remove Unicode spaces | `string_trim(s)`, ASCII whitespace only |
| `v.get(i)` | an `Option` in Rust, a failure in Java | `v[i]`, which fails outside the vector |
| `v.reverse();` as a statement | only a compiler-owned function gives a vector back to its name | `let turned = v.reverse();` |
| `m.insert(k, x)` or `m.remove(k)` as a value | the old value, or nothing, by language | the statement, after `m[k]` or `m.get(k)` |
| `v.sort()` as a value | a new list or nothing, by language | the statement `v.sort();` |
| `v.push(x)` as a value | its result differs between languages | the statement `v.push(x);` |

The owning gate is `language::method_calls`.
