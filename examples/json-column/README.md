# A numeric column from JSON

Use [decode](src/column.spx) to read a flat array of JSON numbers into a
`Vec<f64>`. The [consumer](src/app.spx) imports the function and `Column`
by stable ID. The input is borrowed UTF-8. No general JSON document is built.

```spx
let readings = decode(" [1.5, -2, 3e4] ", 64usize, 3usize);
```

The arguments after the input limit bytes and elements. Check `status`
before reading `data`. All refusals return an empty vector.

| Status | Meaning of the zero-based byte offset |
| --- | --- |
| 0 | End of input including trailing whitespace |
| 1 | First byte beyond the byte limit or 4 MiB, whichever is smaller |
| 2 | First invalid byte, or input length for unexpected end |
| 3 | Start of the next requested element after the element budget is spent |
| 4 | Start of a number outside finite binary64 |

The byte limit is checked first. At each element position the element limit
is checked before parsing another token. Only JSON whitespace is ignored.
A leading plus, extra digit after an initial zero, missing fractional or
exponent digit, nonnumber, nested array and trailing comma are errors.

Nonnegative integers with at most 15 digits convert exactly. Other tokens
use the compiler's decimal conversion. Integers above 2^53 may round.
Negative zero keeps its sign, subnormals are allowed and underflow may
produce zero. Use the [general document route](../../docs/JSON-VALUE-V1.md)
when exact integer text matters.

The scanner advances through the original bytes. It reserves at most
`min(elements, input_bytes / 2)` slots, makes one backing string for byte
slices and passes only the current token to decimal conversion. Long tokens
and whitespace can still cost memory and fuel.

## Local comparison

[measure.py](measure.py) checks the same repeating digits 0 through 9,
first with the column decoder and then with `json_parse` and one traversal.
Both produce a vector and compare every element. [heap.c](heap.c) counts
peak live bytes requested by the emitted C program, replacing the old
request on reallocation. This excludes stack, allocator overhead and
process memory. Steps count the whole interpreted fixture.

| Numbers | Column steps | Tree steps | Column peak bytes | Tree peak bytes |
| --- | ---: | ---: | ---: | ---: |
| 32 | 12,120 | 29,725 | 330 | 1,395 |
| 256 | 95,872 | 233,269 | 2,570 | 10,803 |

These results apply to the integer fixture. Decimal fractions and exponents
take the general conversion path. The Python reference, project test, native
run and two calls to the WebAssembly entry in Node passed locally.

```sh
python3 examples/json-column/reference.py
semaprax test examples/json-column
semaprax run examples/json-column --native
semaprax build examples/json-column --target web -o "$WORK/site"
SPX=/absolute/semaprax CAPTURE=/absolute/scan_capture python3 examples/json-column/measure.py
```

Use a new Web output directory under an existing scratch directory named by
`WORK`. The measurement needs a C11 compiler and the existing
[checked emitter](../../benchmarks/cross-language-v1/ailangcore/scan_capture.rs)
linked to the compiler library. The emitter rechecks canonical source and
graph equality before the allocation probe runs.
