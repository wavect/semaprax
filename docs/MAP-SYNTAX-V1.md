# Map Syntax v1

Status: implemented parse-level normalization with focused local source, graph, interpreter, native C11 and Core Wasm evidence.

Audience: language users, agent authors, and compiler contributors.

These spellings normalize in the parser to the functions of
[String Collections v2](STRING-COLLECTIONS-V2.md). They add no runtime
operation. The right column below is the canonical text. `fmt` prints
`m[key]`, `m.get(key)` and the `for` headers as they are written, where a parse
of the shorter text gives the canonical one byte for byte. `Map<string, i64>` is the
default of the `map_*` functions, so a call written as a function keeps no type
arguments for such a map and gets the declared `<K, V>` for every other one.
`m[key]`, `m[key] = value;` and `for` print `<K, V>` for every map.

| Written | Normalized to |
| --- | --- |
| `m[key]` | `if map_has<K, V>(m, key) { map_get_or<K, V>(m, key, …) } else { map_value_at<K, V>(m, map_len<K, V>(m)) }` |
| `m[key] = value;` | `m = map_set<K, V>(m, key, value);` |
| `for (key, value) in m { … }` | the indexed `while` over `map_key_at` and `map_value_at` |
| `for key in m { … }` | the same loop without the value |
| `map_insert(m, key, value)` | `map_set(m, key, value)` |
| `map_contains(m, key)`, `map_contains_key(m, key)` | `map_has(m, key)` |
| `map_len(m)` and every other `map_*` call without type arguments | the same call |
| `let m: Map<K, V> = map_new(n);` | `map_new(n)` |
| `let m: Map<K, V> = {};`, `Map::new()`, `HashMap::new()` | `map_new()` |
| `Store { index: {} }`, `f({})`, `return {};`, `{}` as the value of a body | `map_new<K, V>()` with the types of the field, the parameter or the result, declared in this file |
| `{"a": 1, "b": 2}` | a block that builds the map with one `map_set` for each entry; the first entry shows the types, and a later entry replaces one with the same key |
| `m.get(key).unwrap_or(fallback)` | `map_get_or(m, key, fallback)` |
| `map_new()` | `map_new(65536usize)`; storage grows with the entries, so the room costs nothing |
| `let mut m = map_new(n);` and then `m.insert(7, "x");` | `let mut m: Map<i64, string> = map_new(n);` ([rule](LIST-SYNTAX-V1.md#an-empty-list)) |
| `map_set(m, key, value);`, `map_insert(m, key, value);` | `m = map_set(m, key, value);` |
| `map_remove(m, key);` | `m = map_remove(m, key);` |
| `m.contains_key(key)`, `m.contains(key)`, `m.has(key)` | `map_has(m, key)` |
| `m.get_or(key, fallback)` | `map_get_or(m, key, fallback)` |
| `m.get(key)` | `if map_has(m, key) { Option<V>::Some { value: map_get_or(m, key, …) } } else { Option<V>::None {} }` |
| `m.is_empty()` | `map_len(m) == 0usize` |
| `m.insert(key, value);`, `m.set(key, value);`, `m.put(key, value);` | `m = map_set(m, key, value);` |
| `m.remove(key);`, `m.delete(key);` | `m = map_remove(m, key);` |
| `for key in m.keys()`, `for value in m.values()`, `for (key, value) in m.items()` | the loop over `m` that binds them |

```semaprax
module app.words;

@id("app.main")
fn main() -> i64
{
    let words: Vec<string> = ["b", "a", "b"];
    let mut counts = map_new<string, i64>(16usize);
    for word in words {
        if map_has(counts, word) {
            counts[word] = counts[word] + 1;
        } else {
            counts[word] = 1;
        }
    }
    let mut total = 0;
    for (word, count) in counts {
        total += string_len(word) * count;
    }
    total * 10 + counts["b"]
}
```

This returns `32`.

## Where it applies

The map must be a parameter or local whose map type the source spells: a
declared `Map<K, V>`, a `map_*` call that returns the map, a call to a function
of the same file that declares a map result, or another such name. Nothing is
inferred from a later use. A function of the file, or an import, that is named
`map_insert`, `map_contains` or `map_contains_key` keeps its own meaning.

A map in a field of a record of the file is read by the same forms, `bag.counts[key]`,
`bag.counts.len()`, `bag.counts.contains(key)`. It changes, and a loop visits it,
where a `let mut` or an `own` parameter holds the record
([a record that changes](LIST-SYNTAX-V1.md#a-record-that-changes)); a loop also where
a plain `let` does. A map of a borrowed record is not read inside a loop
(`SPX-T252`).

A call may lend a map and read it in another argument, as in
`total(counts, counts["a"])`: a read leaves the map in place. Moving it there
stays refused.

The two changing methods are statements. They give no old value back; read
`m[key]` before them.

## A missing key

`m[key]` fails when `m` has no such key, with code 2 of the status domain of
the map: `semaprax.map.v1` for `Map<string, i64>` and `semaprax.map.v2` for
every other map. This is the failure of an index outside the map, as `v[i]`
fails outside a vector. Use `map_get_or(m, key, default)` where a missing key is
expected.

`m[key] = value;` inserts or replaces. It fails with code 1 when a new key
exceeds the capacity.

## Operands

The key and the value are evaluated once, left to right. `map_set` takes the
map first, so when an operand reads the same map the parser binds the operands
to fresh names before the call. This admits `m[key] = m[key] + 1;`.

Both `m.get_or(key, fallback)` and `m.get(key).unwrap_or(fallback)` evaluate
the fallback once after the key, even when the map contains the key. This
applies to maps of rows too. A separate `Option` value follows the
[Option shorthand](PRELUDE-SHORTHAND-V1.md#an-option-with-a-fallback).

Where a map takes a `string`, a `str` view is copied with `string_from_str`.
A `char` there becomes the text of that one character, `string_from_char(c)`, so
`counts[c] = counts.get_or(c, 0) + 1;` counts the characters of a text in a
`Map<string, i64>`. It was `SPX-T205`. The keys then come in the order of the
characters, each as a `string`. This applies to keys and values in all of the
forms above and in `map_*` calls, not to `set_*` calls. `Map<char, V>` stays
`SPX-T274`: the prelude contract v13 names the key types, and its help names
`Map<string, V>`.

## Update statements

`map_set(m, key, value);`, `map_insert(m, key, value);` and
`map_remove(m, key);` assign `m`, which must be `let mut` (`SPX-U101`). These function
forms consume `m` before the other operands, so bind a read of `m` first.
The assignment `m[key] = value;` and the methods `insert`, `set` and `put`
bind reads automatically. For example, `m.insert(next_key(), m[k] + 1);`
calls `next_key()` once before reading `m[k]`, then updates `m`.

## Traversal

Entries come in the order of the map: ascending UTF-8 bytes for `string` keys,
numeric order for `i64`, and `false` before `true`. The loop does not consume
the map. `key` and `value` are copies, so the body may consume them. `_` skips
one of them. A key or value of text is a `string`, not the `str` of a loop over a
vector; [what a loop yields](RANGE-FOR-V1.md#what-a-loop-yields) lists each form.

The body cannot assign the map it visits (`SPX-T284`), and it cannot move it
(`SPX-T252`). Every other value and every other map can change. A failure in
the body releases the key, the value and all maps.

## Returning a changed map

A parameter `mut m: Map<i64, i64>` or `m: mut Map<i64, i64>` takes ownership.
A caller that needs the changed map can return it explicitly, or use one
`&mut` parameter in a function declared in the same file.

```text
fn put(m: &mut Map<i64, i64>, key: i64) {
    m[key] = 9;
}
fn main() -> i64 {
    let mut m: Map<i64, i64> = {};
    put(&mut m, 3);
    m[3]
}
```

The parser writes an `own` parameter and returns the map. The call becomes
`let mut next = put(m, 3);` and the read becomes `next[3]`. A function with
a scalar result returns `(value, m)` and the caller binds both parts. Source
arguments run in order, and the next owner becomes available only on success.
The canonical signature is also the signature other files see.

This form supports plain maps of scalar or text values. The function has a
block body and no contract clauses. A scalar result ends with a named value
or simple expression and may have early `return value;` statements.
Calls occupy a statement in the outer function body, either `put(&mut m, k);`
or `let x = read(k, &mut m);`. The caller passes a `let mut` local or
forwards its own `&mut` parameter. A recursive memoized function can write
`let a = fib(n - 1, &mut memo);` followed by
`let b = fib(n - 2, &mut memo);` so the second call sees the first update.
An alias in another argument, a call inside a branch or loop, or an indirect
call gives `SPX-P106`. Use the explicit form for these and for more than
one changed owner. The usual ownership checks still apply.

## Maps of records and of lists

`Map<K, Row>` takes a `string`, `i64` or `bool` key. A row can be a record
declared in the file, a local variant as described below, or a `Vec` of
scalars, texts or local records.

```text
let mut teams: Map<string, Team> = {};
teams["a"] = Team { name: "Ay", points: 1, scores: [1] };
teams["a"].points += 2;
teams["a"].scores.push(3);
match teams.get("b") { Some(team) => println(team.name), None => println("none") }
for (key, team) in teams { println("{} {}", key, team.points); }
teams.remove("a");
```

A local variant without type parameters fits a row when the tag and all
payloads together take at most eight words. The tag takes one word. Each
payload must be a Copy scalar or a node of the variant itself. A map uses
the same row layout and growth rule as a vector of those cases.

```text
variant Shape { Circle { r: f64 }, Rect { w: f64, h: f64 } }
fn area() -> f64 {
    let mut shapes: Map<string, Shape> = {};
    shapes["a"] = Shape::Rect { w: 2.0, h: 3.5 };
    match shapes["a"] {
        Shape::Circle { r } => 3.0 * r * r,
        Shape::Rect { w, h } => w * h,
    }
}
```

A variant key, an oversized variant row, an owned payload such as `string`,
and an `Option` value still give `SPX-T274`. For an optional scalar, leave
the key absent for `None` and use `match m.get(key)` to read it.

No engine keeps an owner with fields inside a map. The parser writes three names
in the place of the map `m`, and `fmt` prints them:

| Name | Type | Holds |
| --- | --- | --- |
| `m_at` | `Map<K, i64>` | the place of each row |
| `m_keys` | `Vec<K>` | the key of each row |
| `m_rows` | `Vec<Row>` | the rows |

So the text that `fmt` writes and the graph show a map and two lists, not one
value; a second `fmt` changes nothing. Order, a missing key (code 2 of the domain
of `m_at`) and the release of every owner are those of the map and of the lists.

- A parameter and a field of map type are three as well. An `@id("x.teams")` of
  the field gives `x.teams.at`, `x.teams.keys` and `x.teams.rows`. A function that
  returns such a map returns the record `MapOfStringToTeam` with the fields `at`,
  `keys` and `rows`, and `let m = made();` opens it.
- A row that is a list of texts or of records stands in a record with the one
  field `items`, `ItemsOfString`, since a list of such lists has no form.
- `m[k]`, a row in a loop and `m.get(k)` copy the row. A change behind `m[k]`
  copies it, changes the copy and puts it back, as `teams[i].scores.push(3)` does
  in a `Vec<Team>`.
- A row lookup with a fallback saves the position for the original key.
  The fallback may read that map and change other maps. Changing the map
  being read or replacing an enclosing record in the fallback gives
  `SPX-T274`. Evaluate such a fallback in a separate `let` first.
- A row assignment captures its key before evaluating the value. In
  `m[k] = { k = 2; Row { n: 7 } };` with `k` initially 1, the assignment
  still writes to key 1. Inserting or removing rows in the value expression
  can change their positions. Assignment locates the captured key in the
  updated map, replacing its row or inserting it if absent.
- A field or list change reads the row before evaluating the change.
  It writes the changed copy back by key even if a removal moved the row.
  The key must exist at both the read and the write. A missing key at
  either point raises the ordinary map failure 2.
- `m.remove(k);` moves the last row and its key to the place of the removed one.
  So it copies one row, and it can fail for want of memory, which the removal from
  a plain map cannot.

For a read-only scan of one scalar field of a large owned record,
`for k in m.keys() { total += m[k].hot; }` looks up each row by key
and reads the field in place. `for r in m.values()`
takes a copy of the complete row. Use that copy when you need a
snapshot. For the lookup cost and allocation trade, see the
[sorted scan measurements](../benchmarks/cross-language-v1/ailangcore/SCANS-AND-DEPTH.md#reading-one-field-from-a-sorted-map-3190).

The forms are `{}`, `{"a": row}`, `m[k] = row;`, a change behind `m[k]`, `m[k]`,
`m.insert(k, row);`, `m.remove(k);`, `m.len()`, `m.is_empty()`,
`m.contains_key(k)`, `m.get(k)` with `match`, `if let`, `unwrap`, `unwrap_or`,
`is_some` or `is_none`, `m.get_or(k, row)`, the loops above, and the map as an
argument, a field, the value of a `let` and a result. The key of `match m.get(k)`,
`get_or` and `unwrap_or` is a name, a path or a literal. Every other use is `SPX-T274`
with the form to write; so are such a map in a class, a variant or a `Vec`, rows of
a record of another module, and `m = made();`, which has no form for a plain map
either.

## Nested maps

All four `language::printing_web::nested_maps` regressions passed locally.
The [grouped count comparison](../benchmarks/cross-language-v1/ailang/grouped-map/README.md)
matched AILANG v1.10.0 on all three engines.

`Map<K, Map<string, V>>` groups entries by two keys. `K` is `string`, `i64` or
`bool`, and `V` is `string` or a scalar that a map holds.

```text
let mut counts: Map<string, Map<string, i64>> = {};
if !counts.contains_key(group) { counts[group] = {}; }
counts[group][word] = counts[group].get_or(word, 0) + 1;
for group in counts.keys() {
    for (word, n) in counts[group] { println("{} {} {}", group, word, n); }
}
```

| Written | Meaning |
| --- | --- |
| `m[k] = {};` | add an empty group, or remove all entries of the group |
| `m[k][w] = v;`, `m[k].insert(w, v);` | insert or replace in a group that exists |
| `m[k][w]`, `m[k].get(w)`, `m[k].get_or(w, v)`, `m[k].contains_key(w)` | read an entry |
| `m[k].len()`, `m[k].is_empty()` | the size of one group |
| `m[k].remove(w);`, `m.remove(k);` | remove an entry, or a group with its entries |
| `m.len()`, `m.contains_key(k)`, `for k in m.keys()` | the groups |
| `for (w, v) in m[k]`, `for w in m[k]` | the entries of one group |

Every `m[k]` needs the group: a missing one fails with code 2 of the map of
places, also where `get_or` has a fallback for the entry. Groups come in key
order, and entries in the order of the UTF-8 bytes of `w`.

No engine holds a map inside a map. As for other rows, three names stand for `m`:
`m_at` has the number of each group, `m_keys` counts the numbers given, and
`m_rows` is one `Map<string, V>` of all entries. Its key is the number in 13
digits followed by `w`. The file also gets five `grouped_…` functions for each
`V`. Release and failures are those of these plain maps.

Limits:

- `map_new(n)` allows `n` groups, and `n` entries in all groups together. `{}`
  allows 65,536 of each. One more fails with code 1.
- A group is not a value. It cannot be bound, passed, returned or assigned from
  another map, and `for (k, inner) in m` cannot read `inner`.
- The inner key is `string`, and there are two levels.
- The body of `for (w, v) in m[k]` cannot change `m`.
- A value that is a block naming `m` is refused in `m[k][w] = …;`.
- Clearing a group takes one removal for each entry. Its number is kept;
  the number of a removed group is not used again, and `m_keys` keeps its key.
- `m[k].len()` and the start of a loop over a group are binary searches that
  copy one key for each step.

## Refused forms

| Written | Code | Write |
| --- | --- | --- |
| `m[key] += n;` and other compound assignments | `SPX-P106` | `m = map_add(m, key, n);` inserts a missing key; `m[key] = m[key] + n;` needs it |
| `f(x)[key]`, `for (k, v) in f(x)` | `SPX-P106`, `SPX-T284` | bind it: `let m: Map<K, V> = …;` |
| `m[key]` in a contract | `SPX-P106` | `map_has(m, key)` and `map_get_or(m, key, default)` |

A compound assignment is refused because other languages disagree about a
missing key: some insert it and some fail.

The owning gate is `language::map_syntax`.
