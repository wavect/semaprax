# List Syntax v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

These spellings normalize in the parser to the functions of
[Owned Bounded Vec v1](OWNED-BOUNDED-VEC-V1.md) and
[Typed Vec Constructors v1](TYPED-VEC-CONSTRUCTORS-V1.md). Canonical text prints
the explicit form.

| Written | Normalized to |
| --- | --- |
| `[a, b]` | `vec_of<T>(a, b)` |
| `vec![a, b]`, `vec![0; n]` | `[a, b]`, `[0; n]` |
| `v[i]` | `vec_get<T>(v, i)` |
| `v[i]` with `v: Vec<string>` | `vec_str_at(v, i)`, a borrowed `str` |
| `a == b`, `a != b` of two lists | `vec_equal_i64(a, b)`, `!vec_equal_i64(a, b)` ([Equal lists](#equal-lists)) |
| `v[i] = x;` | `v = vec_set<T>(v, i, x);` |
| `rows[i].n` where the record `Sale` owns a text or bytes | `vec_field<Sale>(rows, i, "n")` ([Fields of a row](#fields-of-a-row)) |
| `grid[r][c]` with `grid: Vec<Vec<T>>` | `vec_cell<Vec<T>>(grid, r, c)` ([Nested Vec](NESTED-VEC-V1.md)) |

```semaprax
module app.lists;

@id("app.main")
fn main() -> i64
{
    let mut scores = [10, 20, 30];
    scores[1] = 25;
    let weights: Vec<f64> = [0.5, 1.5];
    let mut total = 0;
    for i in 0usize..vec_len<i64>(scores) {
        total += scores[i];
    }
    if weights[0] == 0.5 { total } else { 0 }
}
```

This returns `65`.

## When an element type is known

The parser uses only what the source declares, never a later use.

A list literal takes its type from the first rule that applies:

1. its place declares `Vec<T>`: `let v: Vec<T> = […]`, a function result or its
   `return`, including the branch values of an `if` in that place;
2. its first element is an integer literal without a suffix, which is always
   `i64`;
3. every element is certainly a `string` or a `str`, as in `["a", "b"]` and
   `[w, "x"]`: the list is a `Vec<string>`, and a `str` is
   [copied](STRING-PLUS-V1.md#a-view-where-a-string-is-declared);
4. every element shows the same scalar, record, tuple or vector type, as in
   `[1.5, 2.5]`, `[City("Graz", 292)]`, `[("a", 1), ("b", 2)]` and
   `[[1.5], [2.5]]`. `[1.5, 2]` has two types and stays refused.

A `vec_*` call takes its type argument from the vector it is given:
`vec_sort_by(cities, "people:desc")` is `vec_sort_by<City>(cities, "people:desc")`.
`vec_with_capacity<T>(n)` has no vector to take it from.

An indexed name must be a parameter or local whose vector type is spelled: a
declared `Vec<T>`, a list literal, a `vec_*<T>` call that returns the vector, a
call to a function of the same file that declares a `Vec<T>` result, or another
such name. Parameters are also indexable in contracts.

## Records without `@id`

A `Vec` keeps rows by the identity of their record. In a file that writes no
`@id` on any type, field or case, the parser gives a record that a `Vec` holds,
and a record that holds a `Vec` (including a single-parameter record with
a `Vec<T>` field), the identities `module.Record` and
`module.Record.field`. `fmt` prints them, and from then on a rename keeps them. A
file that writes one of them says itself what has an identity: there a missing
one is refused with the declaration it belongs to. One record is filled in: with an
`@id("geo.city")` of its own and none on any field, its fields are `geo.city.name`
where the file sorts its rows by a field (`vec_sort_by`) or writes a field of one
(`vec_update_field`), which need them. A Project admits only the
printed text, so its identities are always written.

`City("Graz", 292)` builds a record of the file with one value for each field, in
the order of the declaration. Canonical text names the fields:
`City { name: "Graz", people: 292 }`. A file that has a function of that name
calls the function, and another number of values is `SPX-P106`.

## Fields of a row

Where `rows` is a `Vec` of a record with a `string` or `Bytes` field,
`rows[i].field` reads that field in place, as [`vec_field`](SCOPED-VEC-FIELD-READS-V1.md) does:

| Field | `rows[i].field` is |
| --- | --- |
| a Copy scalar | the value |
| `string` | a `str`, copied where a `string` is declared: `let name: string = rows[i].name;` |
| `Bytes` | a `borrow Slice<u8>` |

The read lends `rows` while the index runs, and a view lends it for as long as
it is used, so taking or changing the rows there is refused (`SPX-T265`, `SPX-H006`). A
record of Copy scalars keeps `vec_get<Sale>(rows, i).n`.

The fields come from the file that declares the record. In a Project that may be
another file: `semaprax fmt` of the Project, or of one of its files, reads the
records that the file imports with `use type` and prints the explicit read,
which is what a Project admits. Every other command sees one file at a time and
refuses the short spelling of an imported row as not canonical (`SPX-G170`).

## A vector in a field

A vector that a record holds is indexed by its path: `day.hours[i]`,
`day.sales[i].name`, `week.first.sales[i].n`. The name must be declared with the
record type, and each field on the way by the record it belongs to, in this file
or an imported one. A view of a text lends a vector that a name holds, so
`day.names[i]` of a `Vec<string>` is a copy, an owned `string`: the provided
function `vec_string_at(day.names, i)`
([provided functions](TEXT-TOOLKIT-V1.md#more-provided-functions)).

A field also stands where a name of a vector could:

| Written | Read as |
| --- | --- |
| `Day { hours: [] }`, `Day { hours: [1, 2] }` | the list with the element type of the field |
| `let row = grid[i];`, `total(grid[i])`, `grid[i] == [1]`, `let p = people[i];` where the row owns data | `vec_clone_at<Vec<i64>>(grid, i)`, a copy; a field `people[i].name` and a cell `grid[i][j]` are read in place |
| `for row in grid { … }`, `for (i, row) in grid.enumerate()`, `for row in grid.rev()` | the loop over the positions, with `let row: Vec<i64> = vec_clone_at<Vec<i64>>(grid, i);` |
| `teams[i].scores`, `teams[i].scores[j]`, `teams[i].scores.len()`, `people[i] with { n: 7 }` | a block that copies the row to a name and reads that |
| `rows[i] = row;` where the row owns data | `rows = vec_replace<R>(rows, i, row);` |
| `grid[i].len()`, `grid[i].is_empty()` | `vec_row_len<Vec<i64>>(grid, i)`, and that compared with `0usize`; no copy |
| `grid[i].push(x);`, `.pop();`, `.clear();`, `.sort();` | a copy of the row, its change, and `vec_replace<Vec<i64>>(grid, i, row)` |
| `fib.push(fib[i - 1] + fib[i - 2]);`, `m.insert(k, m[j] + 1);` | the value is bound before the update takes the list or map. A map key runs first, even when only the value reads the map |
| `[[], [2, 3]]` where `Vec<Vec<i64>>` is declared, `total([])`, `rows.push([])` | `vec_of<i64>()` for each `[]`, with the element type of the row, of the parameter of a function of this file, or of the rows |
| `day.hours.len()`, `day.hours.is_empty()` | `vec_len<i64>(day.hours)`, the same `== 0usize` |
| `day.names.join(", ")` | `string_join(day.names, ", ")` |
| `for x in day.hours { … }` over scalars, also `.rev()` and `for (i, x) in day.hours.enumerate()` | the loop over the positions with `vec_get<i64>(day.hours, i)` |
| `for n in day.names { … }` | the same with a copy of each text; `n` is a `str` that views the copy |
| `for sale in day.sales { … }` over records, also `.rev()` and `.enumerate()` | the same with `vec_get<Sale>(day.sales, i)`, or `vec_clone_at<Sale>` where the record owns data |

`day with { hours: … }` is refused (`SPX-T268`). A function that borrows a vector is
called with a field, in a loop too. A record that holds a vector, or a record that
does, has an `@id`, and so has each field; a file that writes none gets them
(records without `@id`, above).

## A record that changes

A record that owns texts, vectors or maps changes where it stands:

```
let mut shop = Shop { name: "corner", items: [], n: 0 };
shop.items.push(Item { name: "pear", qty: 2 });
shop.items[0].qty -= 1;
shop.n += 1;
show(shop);
```

The fields move to names of their own before the first change, and the record is
built again before the next use of it as a whole. `fmt` prints that:

```
let shop_1 = Shop { name: "corner", items: [], n: 0 };
let shop_name: string = shop_1.name;
let mut shop_items: Vec<Item> = shop_1.items;
let mut shop_n: i64 = shop_1.n;
shop_items.push(Item { name: "pear", qty: 2 });
shop_items[0].qty -= 1;
shop_n += 1;
let shop_2 = Shop { name: shop_name, items: shop_items, n: shop_n };
show(shop_2);
```

(with the statements on `shop_items` in their explicit form). Each step is a move,
so a push copies no list. A name that the file has already gets a number. Nothing
keeps the name `shop`, so no use of it can read a value of before the change.

| Written | Changes |
| --- | --- |
| `shop.items.push(x);`, and every other statement that changes a vector, map or set under a name | the field |
| `shop.items[i] = x;`, `shop.items[i].qty -= 1;`, `shop.counts["a"] = 1;` | an element of the field |
| `shop.n += 1;`, `shop.name += "!";`, `shop.items = [];` | the field |
| `org.teams[i].scores.push(x);`, `outer.inner.items.push(x);` | a vector in a row, a field of a field |
| `shop = grown(shop);` | the record |
| `for (key, n) in shop.counts { … }` | nothing; a loop over a map names what it visits |

The name is a `let mut` or a parameter `shop: Shop`, which such a change makes `own`,
or `shop: own Shop`, and the source shows its
record: by the declared type, a record literal, a call of a function that the file
declares once (also with `?`), a name, a field, a row or `with`. The record is
declared in the same file. The value of a change runs first, so
`shop.n = total(shop);` and `shop.items.push(row(shop));` read the record as it was,
and so does the condition of an `if` whose branches change it.

A changed parameter, a record as much as `v: Vec<i64>` or `m: Map<K, V>`, owns its
argument: the change is one of the function and not of the caller. A caller that uses
the argument afterwards is refused (`SPX-O101`) with the form that gives it back:
`v = put(v, x);` of a function that returns `v`, `let mut next = put(m, k);` for a map,
and `let (value, next) = f(n, m);` beside another result. A plain map or vector
parameter can also spell this transfer `mut m: Map<i64, i64>` or
`v: mut Vec<i64>`. A [map writeback](MAP-SYNTAX-V1.md#returning-a-changed-map)
uses `&mut` at both declaration and call. Other references keep the refusal
with the explicit form to write.

A mutable record with one vector of Copy scalars and up to seven Copy scalar
fields can also pass through an owning helper on each iteration, as in
`for i in 0..3 { t = add(t, i); }`. The [flat-record renewal
rule](OWNING-ITERATOR-RENEWAL-V1.md#authored-flat-record-renewal) requires
an effect-free helper that takes the whole record once and returns the same
type. The helper can write `t.scores.push(i);` and return `t`.

What stays refused:

- A loop, or a branch that goes on, that changes a field and also uses the record
  whole (`SPX-P106`), since it cannot be built there between two changes. Pass the
  fields, `f(shop.items)`, or use the record before or behind the loop. A branch that
  ends in `return`, or that nothing follows, may do both.
- Whole assignments outside the renewal rule inside a loop or such a branch
  (`SPX-U105`, or `SPX-P106` beside a change of a field).
- A record that is borrowed or declared with a plain `let` (`SPX-T203`, `SPX-U109`).
- A record with an invariant (`requires`), which is checked where it is built, and
  one that holds `Bytes`, which has a [renewal](STRING-REPLACEMENT-V1.md) of its own.
- `Vec<Team>` where `Team` holds a vector of vectors, of `Bytes`, of variants or of
  records that own more than texts ([Vector fields](OWNED-LEAF-COLLECTIONS-V1.md)):
  keep the rows of every team in one vector, each with the position of its team. A
  vector of texts, and one of records of texts and Copy scalars, is admitted:
  `org.teams[i].members.push(m)`.

## A vector in a row

A loop over the rows of a declared `Vec<Student>` lends the scalars, texts and bytes of
each row, and no vector. A body that names a vector of the row works on a copy of the
row, which the iteration owns:

```
for student in students {
    println(student.name);
    total += average(student.scores);
}
```

is

```
for borrow student at i in students {
    let copy: Student = vec_clone_at<Student>(students, i);
    println(student.name);
    total += average(copy.scores);
}
```

`fmt` prints that form with names of its own. The copy is made once in an iteration,
however often the body reads `student.scores`, also as `student.scores[j]`,
`student.scores.len()` and `for s in student.scores`. It copies every field of the row
and can fail like `vec_clone_at`. A body that names no vector copies nothing. Where the
source does not show the type of the rows, the loop is `SPX-T284` and its help is this form.

A vector of scalars also changes in its row, where this file declares the record:
`teams[i].scores.push(x);`, `.pop();`, `.clear();`, `.sort();`, `teams[i].scores[j] = x;`
and `teams[i].scores[j] += x;`. No operation writes into a row in place, so each of them
copies the row once, as a [cell](NESTED-VEC-V1.md) does. A vector of records of Copy
scalars changes in the same way, also in one field: `teams[i].members[j].rank -= 1;`.
So does a vector of texts or of records of texts and Copy scalars: `teams[i].tags[j] = x;`,
`teams[i].tags[j] += "!";`, `teams[i].members[j] = m;`. A field that is a text is not
assigned there. The copy of the row then copies every text in it. A read outside a loop
over the rows, `teams[i].members[j].name` or `teams[i].tags.join(", ")`, does too.

```
let row: Team = vec_clone_at<Team>(teams, i);
let mut scores: Vec<i64> = row.scores;
scores.push(x);
teams = vec_replace<Team>(teams, i, Team { name: row.name, scores: scores });
```

One statement costs time in the size of the row. For many changes of one row write this
form once and change `scores` in the middle.

## A row put into another list

A loop lends its rows. `out.push(sale);` and `out[i] = sale;` in
`for sale in sales { … }` put a copy into the other list, which `fmt` prints as
`out.push(vec_clone_at<Sale>(sales, i));`, or `out.push(points[i]);` for a row of
scalars. So does `sales.filter(|sale| …)`. A change of the copy leaves `sales` as it
was. `let kept = sale;`, a call that takes the row for itself, and a loop written
`for borrow sale in sales` stay `SPX-T284`.

## Changing a row or an element

| Written | Read as |
| --- | --- |
| `rows[i].n = x;`, the row owns a text or bytes | `rows = vec_update_field<Sale>(rows, i, x, "n");` |
| `points[i].x = x;`, a Copy row | `let next = vec_get<Point>(points, i) with { x: x }; points = vec_set<Point>(points, i, next);` |
| `rows[i].n += x;`, `points[i].x -= x;` | the same with `rows[i].n + x` as the value |
| `names[i] = x;` on a `Vec<string>` | `names = vec_replace<string>(names, i, x);` |
| `names[i] += "!";` | the same with `names[i] + "!"` as the value |
| `v[i] += x;` on a scalar element | `v = vec_set<i64>(v, i, vec_get<i64>(v, i) + x);` |

A value that reads the vector is bound to a fresh name before the update. An index
other than names, numbers and arithmetic is bound too, so it runs once; for
`v[i] += x` it is refused. A `string` or `Bytes` field of a row is not assigned;
replace the row with `vec_replace`. As the only statement of a match arm,
`rows[i].n = x` and `names[i] = x` keep its refusal; put it in a block.

## Byte arrays

`[1u8, 2u8]` and `[0u8; 4]` are byte arrays everywhere, also beside a declared
`Vec<u8>`; write `vec_of<u8>(…)` there. An empty `[]` is a byte array unless
its place declares a `Vec<T>` or a later use shows one.

## A list of equal elements

| Written | Meaning |
| --- | --- |
| `[0; 25]`, `[0.0; n]`, `[true; n]`, `['.'; n]` | `vec_filled_i64(0, 25usize)` and so on by element type |
| `[""; n]` | `vec_filled_string("", usize_from_i64(n))`, `n` copies of the text |
| `[[0; width]; height]` | `vec_filled_rows_i64(0, …, …)`, a `Vec<Vec<i64>>` |
| `let memo: Vec<Option<i64>> = [None; n];` | `vec_filled_option_i64(None, …)`; the declared `Option` of an `i64`, `f64`, `bool`, `char` or `usize` is the element |

`[Dir::Up; n]` repeats a case of a variant of the file that a vector stores
(#3055). No provided function can name the variant, so the list is a block that
makes the vector and pushes the case `n` times; `fmt` prints the literal again.
A case of any other variant is refused with `SPX-T262`, whose help shows the
loop that fills the list.

These are [provided functions](TEXT-TOOLKIT-V1.md#split-and-lines). The value is
evaluated once, before the count. The count is a `usize`, or an `i64` that
`usize_from_i64` converts: a negative one fails with `semaprax.convert.v1` code 1.
A count beyond the capacity of a `Vec` fails as `vec_with_capacity` does.
`let v: Vec<usize> = [0; 3];` makes the literal a `usize`. An element of another
type, such as a record or a tuple, is `SPX-T262`: push it in a loop.

## Equal lists

In a function body `a == b` compares two vectors of `i64`, `usize`, `u8`, `f64`,
`bool`, `char` or `string` whose element type the source spells: a name, a
literal, a field such as `day.hours`, or a call of the file. Equal lists have the
same length and equal elements in the same order. It is a call of a
[provided function](TEXT-TOOLKIT-V1.md#more-provided-functions) that borrows both, so
`a` and `b` keep their values, and stops at the first difference. A `NaN` equals
nothing. A literal needs the element type of the other side, so a `Vec<usize>` is
compared with `[1usize, 2usize]`. `v == []` is `vec_len<T>(v) == 0usize`. `assert_eq(a, b)` in a test compares the same way.

Lists of records, of bytes or of lists stay `SPX-T207`, and so does a comparison in a
contract. Every such program was refused before.

## An empty list

`let mut out = [];` takes the type of the first later use that shows one, and
`fmt` writes it: `let mut out: Vec<i64> = …;`. Such a use is

- `out.push(x)` or `vec_push(out, x)` where the source shows the type of `x`: a
  scalar, a text, a record, a tuple, a vector, a name or a field declared as one,
  or an `if` of these;
- a call of a function of the file that takes `out`;
- `out` as the result of the function.

`let mut names = map_new(16);` does the same for `names.insert(key, value)`,
`names[key] = value`, `map_set` and `map_add`; without such a use it stays a
`Map<string, i64>`. The scope of the name bounds the search, and a use after a
second binding of the name is not read. Where a method needs the type and no use
shows it, the list is refused (`SPX-T262`) with the declaration to write. Every
such program was refused before.

An empty list that is the whole value of an arm takes the declared type of its
place as one that ends a branch does: `match found(n) { None => [], Some(c) =>
{ … }, }` as the result of a `fn list(n: i64) -> Vec<char>`. It was `SPX-T211`
"`if` branches return different types: Vec<char> and [u8; 0]".

`let mut rows: Vec<Vec<i64>> = [];` with a later `rows.push(row)` begins with room
for the 8,192 rows that a vector of vectors may have: it is
`vec_with_capacity<Vec<i64>>(8192usize)`. Rows that begin otherwise,
`let mut rows = [[1]];`, [grow with a push](METHOD-CALLS-V1.md#push-grows) up to the
same bound. Both were `SPX-T281`.

## Rules of the functions

Bounds, failure status, ownership, capacity and evaluation order are those of
the functions. An index outside the length fails with `semaprax.vec.v1` code 2.

An unsuffixed literal index such as `v[0]` is a `usize`. An index that the file
certainly computes in `i64` is converted as a whole by the checked function, and
`fmt` prints the call:

| Written, with an `i64` named `i` | Meaning |
| --- | --- |
| `v[i]`, `v[i] = x;`, `names[i]` | the read or write at `usize_from_i64(i)` |
| `v[i - 1]` | the read at `usize_from_i64(i - 1)` |
| `v[m[key]]` for a `Map<string, i64>` | the read at `usize_from_i64(m[key])` |
| `grid[r][c]` | `vec_cell<Vec<T>>(grid, usize_from_i64(r), usize_from_i64(c))` |

The arithmetic stays in `i64` with its own overflow check. A value below zero
fails with `semaprax.convert.v1` code 1; it never wraps and never counts from
the end. A value past the end fails as above. Each such index was refused
before (`SPX-T205`, or `SPX-T208` for `v[i - 1]`), so no accepted program
changes. The rule also holds for `vec_get<T>(v, i)` and the other functions the
brackets mean. A negative literal and an index of another type stay `SPX-T205`.

`v[i] = x;` needs `let mut v`. It consumes `v` before it evaluates `x`. Where
`i` or `x` reads `v` and the elements are scalars, as in `v[i] = v[i - 1];`, both
are named first, the index before the element, and `fmt` prints those names.
Other element types still bind the read first.

A `while` or `for` body may build a list, as with `vec_of` and
`vec_with_capacity`: `let row: Vec<i64> = [i, i + 1];`. The iteration owns it
and settles it at its end and at `continue`, `break` and `return`.

A `let` annotation accepts `Vec<T>` for every Copy scalar `T`, as parameters and
results already did.

## A part of a list

| Written | Means |
| --- | --- |
| `v[a..b]`, `v[a..=b]`, `v[..n]`, `v[n..]`, `v[..]` | `(a..b).map(\|i\| v[i])`, a new list with copies |
| `let x = v.remove(i);`, `v.remove(i);` | takes the element at `i` out of `v`; the others keep their order |

Both read each element as `v[i]` does, so a place outside the list fails there. A
range whose end is before its start is empty. `v` is a name with its fields and rows;
of a text write `string_slice(s, a, b)`. `v.remove(i)` needs a `let mut` name whose
list the source shows, by its type, a literal, a call or `split`, and moves the later
elements down one by one. A map has a [`remove`](MAP-SYNTAX-V1.md) by key.

## `map`, `filter`, `fold`, `any` and `all`

```text
let ys = xs.map(|x| x * x).filter(|y| y > 4);
    let mut ys = [];
    for x in xs { let y = x * x; if y > 4 { ys.push(y); } }

let t = xs.fold(0, |a, x| a + x);
    let mut t = 0;
    for x in xs { t = t + x; }

if xs.any(|x| x > 3) { … }
    let mut any_1 = false;
    for x in xs { if !any_1 && x > 3 { any_1 = true; } }
    if any_1 { … }
```

- The receiver is what `for` visits: a list, a call that gives one, `(0..n)`,
  `text.chars()`, `xs.enumerate()` with `|(i, x)|`. `.iter()` before the first stage
  and `.collect()` behind the last one say nothing here and may stay.
- The stages of a chain share one loop. What stands behind them, `.sum()`,
  `.len()`, `[0]`, reads the list that the loop built; `.count()` is its length.
- A closure may read names from outside. A parameter whose name is taken gets
  another one, `x_1`.
- The loop stands before the statement where the statement evaluates the chain
  first, otherwise in a block in the place of the chain. `any` and `all` test
  nothing more once they are settled.
- The element type of the result is the one that the value shows, as for
  `let mut ys = [];`; `SPX-T262` asks for it otherwise: `let ys: Vec<i64> = …;`.
- `filter` on a list of records keeps `SPX-T284`: a row of a list is lent. Behind it
  a `map` to a field, or a record that the closure builds, is a value.
- A closure with `return` or `?`, other stages, and a file that declares a function
  of the same name keep their meaning; the help of `SPX-P201` is the loop.

The gate is `language::list_chains`.

## Refused forms

| Written | Code | Write |
| --- | --- | --- |
| `[1.5, 2]`, `["a", 1]`, `[f(x)]` of an imported `f`, without a declared type | `SPX-T262` | `let v: Vec<T> = […];` or `vec_of<T>(…)` |
| `v.flat_map(\|x\| …)`, `v.map(\|x\| parse(x)?)`, `[x * 2 for x in v]` | `SPX-P201`, `SPX-P106` | `let mut out: Vec<i64> = []; for x in v { out.push(x * 2); }` |
| a list literal in a contract | `SPX-T262` | contracts do not allocate |
| `n[i]` on any other name, `f(x)[i]` | `SPX-P106` | bind it: `let v: Vec<T> = …;` |
| `s[1]`, `s[0..3]` on a text: a character in Python, a byte in Go | `SPX-P106` | `let chars = s.chars();` and `chars[1]`, `string_byte_at(s, 1)`, `string_slice(s, 0, 3)` |
| `v[i]` and `v[i] = x` on `Vec<Bytes>` | `SPX-P106` | a record around the bytes: `chunks[i].data` |
| `v[f(x)] += y` | `SPX-P106` | `let at = f(x); v[at] += y;` |
| `v[i] = x` on `Vec<string>` as the only statement of a match arm | `SPX-P106` | put it in a block |
| `r.items[i] = x` | `SPX-P106` | change the vector under its own name first |
| `rows[i]` whole, or an unknown field of it, where the row owns a text or bytes | `SPX-T281` | `rows[i].field`, or `vec_clone_at<Sale>(rows, i)` |
| `rows[i].name = x` for a `string` or `Bytes` field | `SPX-P106` | `rows = vec_replace<Sale>(rows, i, Sale { … });` |

The stages of an iterator stay refused by decision. The loop is one line longer, names
the element type that the closure would have to infer, and works in every place;
the rewrite of a chain would need that type, a name for the source and a rule for
`return` and `?` inside the closure.

The owning gate is `language::list_syntax`.
