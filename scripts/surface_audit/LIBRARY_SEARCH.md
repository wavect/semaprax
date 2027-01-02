# Find a library operation

Use `semaprax help library <stable-id>` when you know the ID. Otherwise
run this read-only helper from the checkout. The first page includes
complete signature lines, contracts, dependency, provider profile, target
list, package status and declared effects.

```sh
tool=scripts/surface_audit/find_library.py
python3 -I -B "$tool" 'strings has'                  # std.text.contains
python3 -I -B "$tool" 'vector push'                  # std.collections.vec.push
python3 -I -B "$tool" 'get'                          # Vec, Box and get_or
python3 -I -B "$tool" 'index_of' --effect none       # bytes only
python3 -I -B "$tool" 'file read' --effect fs.read   # std.fs.read
python3 -I -B "$tool" 'json decoded_token_eq'        # dec and query
python3 -I -B "$tool" std.int.decimal.add --target core-wasm
python3 -I -B "$tool" Map.has
python3 -I -B "$tool" stdin
```

The last three return zero matches. The decimal provider lacks that
target. The catalog has no Map membership operation. For stdin authoring,
try `semaprax help language author:stdin-json`. A parameter named `stdin`
in `std.process.run` supplies input to a child process.

Check `matches` before choosing. A non-null `next` means repeat with the
same query and filters plus `--cursor <next>`. Use `--max-bytes N` to
limit stdout including the final LF. The default is 2,048 and the range
is 256–16,384. Raise it when an entry cannot fit. Invalid options, cursor
drift and undersized pages exit 2 with diagnostics on stderr only.

To start from an AILANG module name instead, use the
[reference module comparison](REFERENCE_MODULES.md).

## Matching rules

[Search](find_library.py) reads [the generated catalog](../../std/catalog.json).
Exact IDs win. Other `std.` queries must identify an exact module. For
other queries all words must occur in the ID, module or name. Matching
ignores ASCII case and splits on spaces, underscores, dots and hyphens.
Exact name matches sort first, then stable IDs. The query accepts up to
128 characters and starts with a letter or digit. The following extra
terms are alternatives to the literal word in the same position.

| Query word | Additional alternatives |
| --- | --- |
| str, string | text |
| strings | text, string |
| has, membership, substring | contains |
| buffers | bytes |
| vector, list | vec |
| file, files, filesystem | fs |
| environment | env |

`--profile` matches the provider's exact required profile. `--target`
matches its published target list. `--effect` requires a specified effect
or an empty list for `none`. Inspect the full list for additional effects.
All filters intersect. The [standard library specification](../../docs/STANDARD-LIBRARY-V1.md)
defines the scope of these facts. Search grants no authority and cannot
establish consumer admission, behavioral equivalence or backend coverage.
Cursors bind the query, filters, ordered IDs and exact catalog bytes.
The checksum detects drift. Anyone can recompute it.

## Byte comparison

The [local study](library-search.json) covers the nine queries above.
The compiler's complete catalog matched all 260,999 bytes of its checked-in
Markdown. Literal `find:get:0` returned 1,858 bytes on its first page and
7,296 over four pages, including unrelated substrings. The three matching
word entries took 1,196 bytes in one reply. With the three IDs already
known, exact help cost only 480 bytes. Likewise `strings has` took 501
bytes versus 236 for literal `find:contains:0` and 140 for exact help.
The search trades metadata for bytes and can be larger on narrow queries.
These measurements cover response bytes. They exclude command length,
tokenization, startup, and the effort of choosing search terms. The two
searches match different fields.

Use an absolute trusted compiler path and an existing external scratch
directory. Each [measurement](measure_library.py) checks the expected
IDs, exact help bytes for every positive result, literal search pagination,
and the compiler and input file digests. A different compiler changes the
receipt. The [tests](test_find_library.py) also walk all catalog entries
and exercise cursor drift and exact budget boundaries.

```sh
dir=scripts/surface_audit
SPX="$SPX" TMPDIR="$SCRATCH" python3 -I -B -m unittest discover -s "$dir" -p test_find_library.py
TMPDIR="$SCRATCH" python3 -I -B "$dir/measure_library.py" --compiler "$SPX" \
  --scratch "$SCRATCH" > "$SCRATCH/library-search.json"
cmp "$SCRATCH/library-search.json" "$dir/library-search.json"
```
