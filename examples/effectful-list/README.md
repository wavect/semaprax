# Effectful map and filter

[The library](src/list.spx) borrows a `Vec<i64>` and returns a new
`Vec<i64>`. Import either function by stable ID from `effectful.list`.

| Function | Callback | Result |
| --- | --- | --- |
| `map_effect(values, transform)` | `fn(i64) -> i64` | One transformed value per element |
| `filter_effect(values, decide)` | `fn(i64) -> bool` | Original elements for which the callback returned true |

The callback must have an explicit identity. Its effects are checked
independently for each invocation of the helper. The symbolic declaration
`uses { callback.transform }` grants nothing. The caller must declare the
actual effects, the module must permit them and the host must authorize
them. The compiler rejects effects that cannot repeat inside a loop, such
as `fs.write`. The pure operations in `std.list` are unchanged.

[The consumer](src/app.spx) uses `annotate` to map with stdout and
`approve` to filter with stderr. Both reserve space for the input length,
visit elements in order and call the callback once per visit. Empty inputs
make no calls. The filter can leave capacity unused.

## Failure

The first failing callback stops the traversal and keeps its own status. The
unfinished vector is released and never returned. Effects that were already
delivered are not undone, and nothing is retried.

| Host | Output of a failed run |
| --- | --- |
| Interpreter, native | lines of the callbacks up to and including the failing one |
| WebAssembly | none, because output is published only after success |

## Local checks

With the CLI, a C compiler, Python and Node.js available, run

```sh
SPX=/absolute/path/to/semaprax python3 examples/effectful-list/verify.py
```

Local checks compared values, order, call counts and failure prefixes on the
interpreter, native and WebAssembly. Both failing modes were invoked 32 times
per WebAssembly instance. The joined graph distinguished pure, stdout, stderr
and argument-reading callbacks. Missing permissions and grants, an incorrect
signature and a non-repeatable effect were rejected before any output.

The interpreter comparison includes constructing a ramp of integers,
reading argument counts, mapping, filtering and checking the sum. Argument
counts select the route, so the two runs have different offsets but equal
numbers of kept items. Step counts do not measure elapsed time.

| Items | Library | Explicit loops |
| --- | ---: | ---: |
| 1,024 | 79,996 | 85,622 |
| 4,096 | 319,612 | 342,134 |
