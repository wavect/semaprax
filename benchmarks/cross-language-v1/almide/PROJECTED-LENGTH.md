# Byte length of an owned record field

[Almide #5651](https://github.com/almide/almide/issues/5651) motivates
checking what happens **before** reading a stored byte length. This is a
SEMAPRAX-only native probe for #3208 and #3211. It compares three expressions on the
same live, immutable, invariant-free record with two owned strings.

| Source expression | Expected work during 100 reads |
| --- | --- |
| `string_len(pair.left)` | No String clone or constructor request |
| `str_len_bytes(string_as_str(pair.left))` | No String clone or constructor request |
| `consume(pair.left)` | One String clone per read as the positive control |

The consuming control passes the field by value to
`fn consume(text: string) -> i64 { string_len(text) }`. Each call takes
ownership of a fresh copy. The original field must remain live for later
reads. Expect 100 clones and 100 requests, with 900 bytes of overhead
beyond the payload copied for each **batch** of 100.

The second expression forms a [rooted borrowed view](../../../docs/PROJECTED-STRING-VIEWS-V1.md)
and immediately uses it. Keep the record alive and the field in place
through the read. The driver spells out 100 additions to remove loop
admission and loop control from the comparison. Both inputs start with
`é`, contain an embedded NUL, and end with `!`. Python checks the UTF-8
byte counts of 32 and 16,384. After the measured interval, the program
compares both fields to their complete expected strings and returns the
sum only on success. Expected sums are 3,200 and 1,638,400.

## Replay

From the repository root, use a trusted installed SEMAPRAX executable,
Python 3, an installed clang on PATH and an existing writable executable
scratch directory. Use absolute paths for both arguments.

```sh
python3 -IB benchmarks/cross-language-v1/almide/projected_length.py \
  --compiler /absolute/path/to/semaprax --scratch /absolute/path/to/scratch
```

The driver first checks the direct and view source hashes and read count
against [the original measurements](projected-length.json). It runs six
serial builds in temporary directories. Only the
build subprocess sees a private clang shim first on PATH. The shim checks
the compiler argument shape, saves the emitted C, inserts counters into
a separate copy and invokes the preselected clang once at `-O0`. It keeps
the C11 and warning flags. No package installation is required.

The two `probe.mark` calls delimit the interval after construction and
before the final owner checks. The counters observe entries to
`spx_string_clone`, actual malloc requests inside `spx_string_from_literal`,
their size arguments including the 8-byte header and trailing terminator,
and payload bytes passed to the successful constructor's memcpy. The
driver checks the relevant emitted C shapes and reconciles each counter
against the sizes and clone count. No other allocation sites are counted.
These are logical requests in instrumented emitted C. They do not measure
physical memory traffic, peak live storage, UTF-8 validation work or time.
No checked allocation plan or admission rule changes.

JSON on stdout includes source, driver, compiler and C hashes for successful
cases. Source or target refusals get separate rows without counters and an
overall nonzero exit. Build infrastructure errors, C shape drift, wrong
results and unexpected counts fail the probe. A future optimization of
the positive control requires review before updating its expectation.

## Observations at f03b1f382

In the [first run](projected-length-200.json) the [200-read driver](https://github.com/wavect/semaprax/blob/5cb42bdeb/benchmarks/cross-language-v1/almide/projected_length.py)
produced both direct sums but the view versions hit SPX-H006. The 256
shared-loan limit counts both views and borrowed calls. Those two cases
have no allocation measurement. We reduced **both** unrolled programs
to 100 reads to compare the same number of operations.

| UTF-8 bytes | Sum on both paths | Direct clones | Direct bytes requested | Direct bytes copied | View clones / bytes requested / bytes copied |
|---:|---:|---:|---:|---:|---:|
| 32 | 3,200 | 100 | 4,100 | 3,200 | 0 / 0 / 0 |
| 16,384 | 1,638,400 | 100 | 1,639,300 | 1,638,400 | 0 / 0 / 0 |

The [original 100-read driver](https://github.com/wavect/semaprax/blob/1e2ef2f08/benchmarks/cross-language-v1/almide/projected_length.py)
checked for a clone on every direct read. Its [four native runs](projected-length.json)
retained both original fields.
For repeated inspections of one unchanged field, keep a single borrowed
view while its owner stays live. The table measures the inline view form.
This probe says nothing about another language's timing.
