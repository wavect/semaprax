# Read an exact JSON integer

[The example](src/app.spx) reads `4.20e1` from borrowed bytes and returns
`42`. It also accepts `42.0`, `4200e-2` and any other valid JSON spelling of
the same number. `9007199254740993.0` keeps its low bit. Negative zero
becomes zero. A fractional value like `1.0000000000000001` fails admission.

```sh
semaprax run examples/json-integer
semaprax test examples/json-integer
```

Include [src/exact.spx](src/exact.spx) in the sources of a
`useful-data.v1` Project with the [manifest's](semaprax.toml)
`std.data.json.scan` dependency. Import the following functions by stable
ID as in [src/tests.spx](src/tests.spx). Each takes a borrowed `Slice<u8>`.

| Predicate | Checked reader | Input |
| --- | --- | --- |
| `json.exact.document_fits` | `json.exact.read_document` | One JSON document containing a number, with optional JSON whitespace |
| `json.exact.fits` | `json.exact.read` | A number in the half-open byte range `[start, end)` with two additional `usize` arguments |

Call the predicate first on untrusted data. A true result admits exactly
the mathematical integers from −9223372036854775808 through
9223372036854775807. The reader checks the same precondition, so a failed
read cannot be mistaken for zero.

For a number inside a larger document, [validate the whole document](../../docs/STRICT-JSON-SCAN-V1.md)
and locate a value with the scanner. Pass the original view, the value
position and its `decimal_end`. The span predicate checks bounds, adjacent
JSON delimiters or whitespace, and the complete number grammar. It rejects
cuts such as the `1` in `[1.2]`. The caller remains responsible for the
surrounding grammar and for locating a value outside quoted text.

The converter counts fractional digits and trailing zeros, then applies
the signed decimal exponent. It caps the exponent magnitude at the byte
length plus 19. Even if every source byte could cancel one decimal place,
a larger magnitude would leave a nonzero number fractional or too large.
Zero needs no scaling. The remaining nonzero coefficient can require at
most 18 appended zeros. Accumulating toward the negative endpoint allows
the full signed range with a check before every multiply and subtract.
The work is linear in input length with constant auxiliary space. The
selected execution profile's input and fuel limits still apply.

## Reproduce the checks

Set `SPX` and `SPX_RLIB` to a matching executable and Rust library from this
revision. Set `TMPDIR` to a writable scratch directory. With Python 3, Rust,
a C11 compiler and Node.js available, run

```sh
python3 examples/json-integer/tests/verify.py
```

The verifier checks formatting, persistent Project graph identities,
borrowing, effects and contracts. It exercises three failed preconditions
and the `SPX-T205` diagnostic for a signed offset. On each execution route
it checks 88 cases covering whole documents, exact spans, huge exponents,
i64 boundaries and malformed input. Expectations use Python's JSON parser
and `Decimal`, with explicit answers for exponents beyond Decimal's range
and for invalid spans.

### Matched JSON study

The verifier checks the SHA-256 digest of the [recorded AILANG v1.2.0 study](../../benchmarks/cross-language-v1/ailang/json/local.json)
and selects all 25 rows with an `exactInt` reference. It recomputes each
answer from the original number lexeme. On SEMAPRAX it checks the original
single-field object bytes, strictly validates the document, locates the
member and checks its span before conversion. A match includes correctly
declining a nonintegral or out-of-range value after successful JSON parsing.

| Route, 25 documents each | Matches | Value disagreements | Decode errors |
| --- | ---: | ---: | ---: |
| SEMAPRAX interpreter | 25 | 0 | 0 |
| SEMAPRAX native C11, `-O2` | 25 | 0 | 0 |
| SEMAPRAX private Core Wasm | 25 | 0 | 0 |
| AILANG default, recorded | 16 | 8 | 1 |
| AILANG bytecode, recorded | 16 | 8 | 1 |
| AILANG strict bytecode, recorded | 16 | 8 | 1 |

The recorded decode error was `1e400`. SEMAPRAX accepts its JSON syntax
and declines the integer conversion. This local comparison covers only
the specified documents and integer-access behavior. The verifier reuses
the [private literal-byte Wasm fixture](../integer-columns/wasm.mjs).
Public Web exports, general object lookup, speed and hosted execution are
outside these checks.
