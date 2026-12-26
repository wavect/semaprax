# Compact scalar source packets

Status: Implemented for packing and unpacking `i64v1` packets.

Audience: Agent authors and developers of tools that exchange source files.

Use `semaprax source-packet unpack` to turn a single JSON answer into
one or more independent SEMAPRAX source files. Each file has the same
module name and its own declarations. Labels select alternatives. They
are never interpreted as paths. Library functions need no `main`.

```sh
semaprax source-packet unpack <<'JSON'
["i64v1","garden.math",{"delta":[["old.delta","diff","x y","x - y"],["old.sample","sample","","diff(9, 2)"]]}]
JSON
```

The result is a compact JSON object on stdout, without a trailing newline.
Its keys retain the input order. The value under `delta` decodes to this
source, including a final newline.

```spx
module garden.math;

@id("old.delta")
fn diff(x: i64, y: i64) -> i64
{
    x - y
}

@id("old.sample")
fn sample() -> i64
{
    diff(9, 2)
}
```

## Send canonical files to an agent

Use `semaprax source-packet pack` to encode the JSON object produced by
`unpack`. Supply the object on stdin. The command accepts a nonempty
ordered set of labels and canonical source strings with the same module
name. It emits one compact `i64v1` array with the labels and declarations
in their original order. JSON whitespace and escape choices may change.
The decoded source strings must remain byte-identical.

```sh
semaprax source-packet pack <<'JSON'
{"small":"module m;\n\n@id(\"m.f\")\nfn f(x: i64) -> i64\n{\n    x + 1\n}\n"}
JSON
```

This returns `["i64v1","m",{"small":[["m.f","f","x","x + 1"]]}]`.
An agent can edit the expression and return a packet for the receiver
to unpack and check in its project. A change to a declaration body
keeps the explicit ID unless the author edits it.

The encoder extracts candidate rows, runs the same decoder described
below and compares the entire ordered result with the input. It never
strips comments, normalizes CRLF, invents an ID, or drops a declaration.
An unsupported file, repeated decoded label, mixed module or invalid
size rejects the batch with exit 1, empty stdout and
`source-packet: invalid i64v1 sources` on stderr. The same per-file,
input and output limits apply in both directions. Neither command
reads files, resolves dependencies or runs a program.

## Packet input contract

Supply exactly three elements in a UTF-8 JSON array.

1. The string `i64v1`.
2. The module name.
3. A nonempty object mapping distinct labels to nonempty arrays of rows.
   A row contains four strings in order, giving the explicit stable ID,
   function name, parameter names separated by one space, and one expression.
   Use the empty string for no parameters.

Labels and names use ASCII letters, digits and underscores, with no leading
digit. A module or ID may join these names with dots. Functions and IDs
must be unique within one file. Parameter names must be distinct within
one row. All parameters and results are `i64`.

The body is one printable ASCII line. Use decimal integer literals,
parameters, calls to functions in the same file with the declared number
of arguments, integer negation and arithmetic, comparisons, lazy
`&&` and `||`, and `if` expressions. Conditions must be boolean. Each
function must return an integer. Omit comments, extra declarations and
statements. The reconstructed source must parse and match its canonical
format byte for byte, including spaces in the body.

| Limit | Maximum |
| --- | ---: |
| Input including whitespace | 65,536 bytes |
| Expanded source per label | 8,192 bytes |
| Entire JSON response including escapes | 65,536 bytes |
| Tokens per body, excluding the end marker | 256 |
| Nested delimiter pairs per body | 32 |

The command checks the whole packet before emitting any source. An
invalid packet exits 1 with empty stdout and the diagnostic
`source-packet: invalid i64v1 packet` on stderr. No file is written.
The command neither loads a project nor executes the result. Check the
selected file in its owning project to validate names, linkage and other
program obligations. A decoded packet supplies no verification evidence
or authority.
