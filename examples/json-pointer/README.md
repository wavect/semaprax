# Look up a JSON Pointer

[The example](src/app.spx) looks up `/a/1` in `{"a":[0,42]}`. The result
starts at byte 8 and ends just before byte 10. The program returns the
length of the token `42`, which is 2.

```sh
semaprax run examples/json-pointer
semaprax test examples/json-pointer
```

Include [pointer.spx](src/pointer.spx) in an `owned-data-api.v1` project's
sources and declare the three dependencies from [the manifest](semaprax.toml).
Import `pointer.lookup` and `std.data.json.scan.value_end` by stable ID as
in the example. Both the JSON document and the pointer are borrowed
`Slice<u8>` values.

- `lookup(input, path)` returns a zero-based byte offset into the exact input
  view. **A result equal to `byte_len(input)` means failure.** This includes
  malformed input, a malformed pointer and a missing value.
- On success, use `value_end(input, start, 32usize)` on the same immutable
  view. The half-open range `[start, end)` includes quotes, escapes, number
  spelling and container delimiters. It excludes surrounding whitespace.
  Use `byte_range(input, start, end)` for that borrowed token.

## Pointer rules

Supply the UTF-8 string form of [RFC 6901](https://www.rfc-editor.org/rfc/rfc6901#section-3).
An empty path selects the root. Each literal slash begins a token, so `/`
selects an empty member name. Decode `~1` as slash and `~0` as tilde once,
so `/~01` selects the name `~1`. Other tilde escapes fail. URI fragments
such as `#/a` fail and percent signs remain literal.

Object names compare byte for byte after decoding JSON escapes, including
surrogate pairs and controls. There is no Unicode normalization. An array
accepts only `0` or a nonzero ASCII digit followed by zero or more ASCII
digits. An append marker, an out-of-range index or a leading zero fails.
The same tokens can be ordinary object names. A scalar has no children.

## Limits and cost

Each lookup uses the [strict scanner](../../docs/STRICT-JSON-SCAN-V1.md)
to check the entire document before traversal. It accepts at most 32 open
containers and rejects trailing data, invalid UTF-8, malformed strings and
duplicate decoded names within any object, including unselected branches.
The pointer must also be valid UTF-8.

The reader uses a fixed number of scalar cursors. It allocates no tree,
index or key buffer. Before multiplying by ten and adding a digit, it
checks that the new index would be smaller than the document's byte length.
No array in that document could contain a larger valid index.

For a document of `n` bytes and a path of `p` bytes, traversal scans the
path and the visited siblings in O(n + p) time. Whole-document duplicate
checks rescan earlier members and can raise the total to O(n² + p).
The selected project's byte and execution limits still apply.

## Reproduce the checks

Set `SPX` and `SPX_RLIB` to a matching SEMAPRAX executable and Rust library
from this revision and `TMPDIR` to writable scratch space. With Python 3,
Rust, a C11 compiler and Node.js available, run

```sh
python3 examples/json-pointer/verify.py
```

The verifier checks canonical source, a stable Project query including the
graph revision, persistent identities, effects and a compile-time type
diagnostic. It cross-checks hand-marked token spans with Python's JSON
decoder and generates SEMAPRAX callers for successful and refused lookups.
The same callers run in the interpreter, compiled C11 and a private Core
Wasm fixture with repeated entry. The project exports no public Web API.
