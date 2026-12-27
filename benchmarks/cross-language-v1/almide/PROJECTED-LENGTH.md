# Byte length of an owned record field

[Almide #5651](https://github.com/almide/almide/issues/5651) motivates
checking what happens **before** reading a stored byte length. This is a
SEMAPRAX-only native probe for #3208. It compares two expressions on the
same live, immutable, invariant-free record with two owned strings.

| Source expression | Work checked during 200 reads |
| --- | --- |
| `string_len(pair.left)` | One String clone per read as the positive control |
| `str_len_bytes(string_as_str(pair.left))` | No String clone or constructor request |

The second expression forms a [rooted borrowed view](../../../docs/PROJECTED-STRING-VIEWS-V1.md)
and immediately uses it. Keep the record alive and the field in place
through the read. The driver spells out 200 additions to remove loop
admission and loop control from the comparison. Both inputs start with
`é`, contain an embedded NUL, and end with `!`. Python checks the UTF-8
byte counts of 32 and 16,384. After the measured interval, the program
compares both fields to their complete expected strings and returns the
sum only on success. Expected sums are 6,400 and 3,276,800.

## Replay

From the repository root, use a trusted installed SEMAPRAX executable,
Python 3, an installed clang on PATH and an existing writable executable
scratch directory. Use absolute paths for both arguments.

```sh
python3 -IB benchmarks/cross-language-v1/almide/projected_length.py \
  --compiler /absolute/path/to/semaprax --scratch /absolute/path/to/scratch
```

The driver runs four serial builds in temporary directories. Only the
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
