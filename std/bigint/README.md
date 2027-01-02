# Exact signed integers

Add this dependency to an `owned-data-api.v1` Project.

```toml
[dependencies]
std.bigint = "^0.1.0"
```

Import the result type along with the function. The [example](src/examples.spx)
uses the product of two independent counts to compute 2²²⁴.
The [division test](src/tests.spx) shows how to consume both outputs.

| Function | Accepted input | Result |
| --- | --- | --- |
| `parse` | One byte slice | `Integer` with canonical text |
| `compare` | Two byte slices | −1, 0 or 1 for less, equal or greater. Invalid input returns 2. |
| `add`, `subtract`, `multiply` | Two byte slices | `Integer` with the exact result |
| `divrem` | Dividend and divisor byte slices | `Division` containing the quotient and remainder |

Inputs are borrowed ASCII bytes with an optional minus and 1 to 128 decimal
digits. Leading zeros count. Zero always renders as `0`. Results can be
wider than the inputs, up to 129 digits for sums and 256 for products.
Check the length before feeding a wide result into another operation.
There is no floating-point conversion, whole-operand machine integer
conversion, rounding of products or silent truncation to fit the next call.

Division truncates toward zero. For example, −17 divided by 5 returns −3
and −2. The remainder is zero or has the dividend's sign and a magnitude
strictly below the divisor's. Multiplying the quotient by the divisor and
adding the remainder recovers the dividend.

Check `fault` before using any returned bytes. Success is 0, malformed
input is 1, an oversized operand is 2 and a zero divisor is 4. Every output
buffer is empty on refusal. The left input is checked first. More than
129 bytes fails the size check before the digit scan. Within 129 bytes,
malformed syntax takes precedence over excess digits.

## Work and storage limits

For input lengths *n* and *m*, parsing, comparison, addition and subtraction
use linear work. Multiplication sums at most 128 products per column and
uses O(*nm*) work. Long division estimates each quotient digit from up
to 16 leading digits and corrects an overestimate with one addition.
Its work is O(*n* + *m* + *m* × max(0, *n* − *m* + 1)) for canonical
magnitudes. The compiler's ordinary allocation and execution budgets apply.

Multiplication needs at most 256 workspace bytes and 257 output bytes.
Division keeps at most 129 workspace bytes alongside two output buffers of
at most 129 bytes each. Comparison allocates no byte buffer. Inputs,
record metadata and host overhead are separate. These are bounded private
Project operations. No arbitrary-precision primitive, public Web export,
mobile build or hosted deployment is claimed.

## Local Core Wasm measurements

Measured on Apple M3 Pro with Node 24.15.0. Each row is the median of 11
calls after four warm-up calls. The program checks the exact answer during
each call. The operands are a negative run of nines and a positive run of
sevens. The division tests halve the width of the second operand. Peak
storage counts live owned byte payloads in the instrumented host. It
excludes the module's fixed memory, input literals, transient copies and JS
objects. Timings include host calls and validation of the output. These
figures describe this fixture and machine only.

| Operation | Operand digits | Median µs | Peak live bytes |
| --- | --- | ---: | ---: |
| Multiply | 8 × 8 | 52.6 | 33 |
| Multiply | 32 × 32 | 339.0 | 129 |
| Multiply | 64 × 64 | 1755.1 | 257 |
| Multiply | 128 × 128 | 9169.0 | 513 |
| Divide with remainder | 8 ÷ 4 | 50.4 | 20 |
| Divide with remainder | 32 ÷ 16 | 277.6 | 68 |
| Divide with remainder | 64 ÷ 32 | 610.4 | 132 |
| Divide with remainder | 128 ÷ 64 | 1770.0 | 260 |

Run the [independent consumer checks](../../tests/project/standard_library/bigint.rs)
and the local measurement together with the following command.

```sh
cargo test --locked -p semaprax --test project -- standard_library::bigint:: --include-ignored --nocapture --test-threads=1
```
