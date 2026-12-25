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
`map_remove(m, key);` assign `m`, which must be `let mut` (`SPX-U101`). Like
`v.push(x);`, the statement is exactly the assignment it prints: it consumes
`m` before the other operands, so bind a read of `m` first. `m[key] = value;`
does that itself.

## Traversal

Entries come in the order of the map: ascending UTF-8 bytes for `string` keys,
numeric order for `i64`, and `false` before `true`. The loop does not consume
the map. `key` and `value` are copies, so the body may consume them. `_` skips
one of them. A key or value of text is a `string`, not the `str` of a loop over a
vector; [what a loop yields](RANGE-FOR-V1.md#what-a-loop-yields) lists each form.

The body cannot assign the map it visits (`SPX-T284`), and it cannot move it
(`SPX-T252`). Every other value and every other map can change. A failure in
the body releases the key, the value and all maps.

## Refused forms

| Written | Code | Write |
| --- | --- | --- |
| `m[key] += n;` and other compound assignments | `SPX-P106` | `m = map_add(m, key, n);` inserts a missing key; `m[key] = m[key] + n;` needs it |
| `f(x)[key]`, `for (k, v) in f(x)` | `SPX-P106`, `SPX-T284` | bind it: `let m: Map<K, V> = …;` |
| `m[key]` in a contract | `SPX-P106` | `map_has(m, key)` and `map_get_or(m, key, default)` |

A compound assignment is refused because other languages disagree about a
missing key: some insert it and some fail.

The owning gate is `language::map_syntax`.
