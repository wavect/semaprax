# String Collections v2

Audience: language users and compiler contributors.

Status: partial, with focused local interpreter, native and Node Wasm
checks. See the [completion matrix](COMPLETION-MATRIX.md) for scope.
The collection implementation is private to the compiler and its runtime.

## Types and ownership

`Map<K,V>` accepts keys `string`, `i64`, or `bool`. Values may be `string`
or any Copy scalar: `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, `bool`.
`Set<K>` accepts the same three key types. Both are uniquely owned, never Copy.
Bare types, unsupported arguments and authored declarations shadowing these
compiler types remain errors.

Collections can move through explicit `own` parameters and results. Explicit
`borrow` parameters permit reads without consuming the collection. Bounded
monomorphic record fields may hold collections alongside String, Bytes and Copy
scalars, including nested admitted records. Record identities and field identities
remain authenticated. Generic, resource, view and invariant-bearing records are
outside this executable record profile; unchecked invariants are never admitted.

A helper may read a typed Map or Set through a borrowed record field,
including a nested field. The checked path must resolve to the exact
parameter type. The caller retains the record and may read it again.
Nested typed collection leaves participate in cleanup schema v7 selection
under the same depth rule as owned String and Bytes leaves. A conditional
returning a collection transfers only the selected branch's owner into
the result slot.

```text
@id("counts.add")
fn add(counts:own Map<string,i64>, key:string)->Map<string,i64> {
  map_add(counts,key,1)
}
@id("counts.read")
fn count(counts:borrow Map<string,i64>, key:string)->i64 {
  map_get_or(counts,key,0)
}
```

The older unparameterized operations still select `Map<string,i64>` and retain
their `core.map.*` identities and `semaprax.map.v1` status domain. V2 lifts their
local-only transport restriction and adds `map_remove(map,key)`. Explicit generic
operations use separate `core.collection.*.v2` identities. Generic
`Map<string,i64>` retains its legacy carrier and status domain.

## Operations

Canonical generic calls spell their type arguments. [Map Syntax
v1](MAP-SYNTAX-V1.md) supplies them for a declared map, and adds `m[key]`,
`m[key] = value;` and `for (key, value) in m`. The first argument of a
mutation is consumed; its result owns the successor. Read operations borrow
their collection. String keys and values are borrowed on input and copied into
entries. String read results are fresh owners, so they survive removal or
destruction of the collection.

| Operation | Result and behavior |
| --- | --- |
| `map_new<K,V>(capacity)` | Empty `Map<K,V>` with a `usize` capacity limit |
| `map_set<K,V>(map,key,value)` | Insert or replace, returning the successor map |
| `map_add<K,i64>(map,key,delta)` | Insert or checked addition; only `i64` values |
| `map_remove<K,V>(map,key)` | Remove if present, returning the successor map |
| `map_get_or<K,V>(map,key,fallback)` | Stored value or fallback |
| `map_has<K,V>(map,key)` | Boolean membership |
| `map_len<K,V>(map)` | Entry count as `usize` |
| `map_key_at<K,V>(map,index)` | Key at a checked `usize` index |
| `map_value_at<K,V>(map,index)` | Value at that same ordered index |
| `set_new<K>(capacity)` | Empty `Set<K>` |
| `set_insert<K>(set,key)` | Insert if absent, returning the successor set |
| `set_remove<K>(set,key)` | Remove if present, returning the successor set |
| `set_has<K>(set,key)` | Boolean membership |
| `set_len<K>(set)` | Unique key count as `usize` |
| `set_key_at<K>(set,index)` | Key at a checked ordered index |

```text
let mut labels=map_new<i64,string>(8usize);
labels=map_set<i64,string>(labels,2,"second");
labels=map_set<i64,string>(labels,-1,"first");
let saved=map_get_or<i64,string>(labels,2,"missing");
labels=map_remove<i64,string>(labels,2);
let mut seen=set_new<string>(8usize);
seen=set_insert<string>(seen,saved);
seen=set_insert<string>(seen,saved);
let unique=set_len<string>(seen);
```

Where the source spells the type of a set, as in `let mut seen: Set<string> =
set_new<string>(8usize);`, a parameter or a field of a record, `seen.add(key);`
and `seen.insert(key);` are `seen=set_insert<string>(seen,key);`, and
`seen.remove(key);` is the assignment of `set_remove`. `seen.contains(key)`,
`seen.has(key)`, `seen.len()` and `seen.is_empty()` read it. `fmt` prints the
calls.

Indices enumerate ascending unsigned UTF-8 bytes for String keys, signed
numeric order for `i64`, and `false` before `true` for Boolean keys. Replacing
a value leaves its key position unchanged. Removing a missing key and inserting
an existing set key are successful no-ops. Capacity counts live distinct keys;
removal makes that space available again.

### How much a map holds

This table owns the limits of maps and sets, the same on the interpreter,
native C11 and the web.

| Collection | Most entries | Named by |
| --- | --- | --- |
| `Map<string,i64>` | 1048576 | `MAX_MAP_CAPACITY` in `src/string_ops.rs` |
| other `Map<K,V>`, `Set<K>` | 65536 | `MAX_CAPACITY` in `src/map_ops.rs` and the prelude contract (`capacity_max`) |

A larger capacity is code 3. `map_new` names the capacity and nothing raises it
later, so a program that cannot know the number of keys asks for the limit;
storage grows with the entries. The prelude contract v13 is pinned by digest
and names 65536 for the typed operations. A larger limit for them needs a new
contract version, which is the owner's decision, so it stays.

A web module numbers entries with 16 bits. The host takes a map over with its
65,537th entry. All texts in maps and sets of one run share 64 MiB there.

The storage is a sorted sequence, not a hash table: there is no load factor and
no probing. A lookup compares about 20 keys in a full map. An insertion or a
removal also moves entries of one [chunk](#ordered-construction), so its cost
hardly depends on the size of the map or on the order of the keys.
The storage routines alone, with eight-byte text keys on one busy Apple laptop:

| Entries | Native, random order | Node host, random order | Node host, key order |
| ---: | ---: | ---: | ---: |
| 65536 | 0.02 s | 0.1 s | 0.03 s |
| 262144 | 0.2 s | 0.5 s | 0.1 s |
| 1048576 | 1 to 2 s | 2 to 3 s | 0.5 s |

A million lookups in the full map take 1 to 2 s, natively and on Node.

## Ordered construction

The interpreter, generated native helpers and Wasm JavaScript host
remember whether the last distinct key was inserted at the start, at
the end or in the interior. An update checks that end first when known
and otherwise starts in the middle. It compares actual keys, then uses
binary search on any remaining interval. An empty map needs no comparison.
Replacement and removal may leave the hint unchanged. It carries no key,
owner or index. Lookup and removal always begin with normal binary search.

This applies to both map profiles and typed sets. Sorted builds require
one key comparison per insertion after the first.

The sorted sequence is divided into chunks: at most 512 entries in the
interpreter and 4,096 in the JavaScript hosts. In native code a map of up to 256
entries is one chunk, and a larger one has chunks of at most 64 entries, or up to
512 as their number grows. Elsewhere a map that fits is one chunk. A full chunk splits in half, except at either end of the map, where
a new chunk begins, so sorted input fills its chunks. After a removal two
neighbours that fill half a chunk or less together become one. How the entries
are divided is not observable. Without memory for a chunk nothing changes.

A native entry with a text key also holds the first eight bytes of the key as a
number, so most comparisons do not read the key. An operation reads a key that
is a view, a literal, a slice or the digits of a number where it is, unless a
later operand could end its owner. An insert copies the key once.

A chunk is a double-ended queue in the interpreter and a growing ring in native
code and both JavaScript hosts. Inserting or removing at either end moves no
surviving entries except during geometric growth. A middle edit moves the
shorter side: at rank `r` of a chunk of `n` entries `min(r, n - r)` of them.
JavaScript uses dense appends until the first edit that needs separate rank
storage. That transition initializes the rank array once in linear time. It
keeps entries in stable slots and shifts only slot IDs of 16 bits. A map of more
than one chunk also has a number for each key, of six bytes after the prefix
that all its keys share, and reads two keys only where their numbers are equal;
keys that differ later than that cost a full comparison. Ranks always
refer to logical order, including when storage wraps across slot zero.
Module memory of a web program keeps its single ring of 16-bit numbers: it holds
at most 65,536 entries, so one change moves at most 64 KiB of numbers, and
65,536 entries in random order take 0.03 to 0.05 s there.

Reads by rank find the chunk by binary search and the slot in constant time.
String copying and comparison also depend on byte length. [Measurements](../benchmarks/cross-language-v1/ailangcore/SCALE.md)
separate comparisons, relocations and elapsed time.

## Failures and settlement

Typed collections use `semaprax.map.v2`; the legacy String/i64 map uses
`semaprax.map.v1`. Both have the same codes:

| Code | Meaning |
| ---: | --- |
| 1 | A new distinct key exceeds capacity |
| 2 | An indexed read is outside the live entry count |
| 3 | Requested capacity exceeds the [limit](#how-much-a-map-holds) |
| 4 | `map_add` would overflow `i64` |

Failure is sticky. Arguments evaluate left to right, owned calls commit at
their authenticated boundary, and canonical cleanup releases each live owner
exactly once. String allocation, copying and collection destruction use the
existing checked lifecycle. A host adapter cannot replace the selected status
or publish a partial result.

## Projection and verification

The additive Prelude v13 builds on sorting's v12 and published record-iterator
v11; earlier contract bytes stay frozen. Source and independent HIR admission
authenticate the exact closed collection arguments. Compiler operation types,
record layouts, cleanup/replay and backend carriers agree on ownership.

The focused corpus lives in `tests/language/map_collections_v2.rs`;
Wasm provider and hostile-HIR cases are owned by the corresponding collection
modules. Project v25 Stream Text helper transport must use the same exact
collection and record admission. Completion requires those selected executable
checks, including deterministic order, copies surviving removal, failures,
settlement, function transport and record transport. It does not imply a public
generic ABI, arbitrary collection nesting or hosted validation.
