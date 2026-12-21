# Eight-byte checked execution witness

Run with an existing SEMAPRAX compiler and an existing private scratch directory.

```sh
python3 -I -B benchmarks/cross-language-v1/rattle/prefix_execution.py \
  --compiler /absolute/path/to/semaprax --scratch /absolute/path/to/scratch
```

The command writes temporary source only under scratch, checks and runs it,
then removes it. It reports source and compiler SHA-256 digests and each
observed result as JSON. Nonzero exit means the complete regression did not
pass. Each successful `run` includes the compiler's regular source checking.

The independent Python oracle interprets each signed i64 as its unsigned
64-bit bit pattern. Eight cases differ first at positions 0 through 7, with
the last using the sign bit. Eight more start with −1 and flip one bit
in each successive byte to exercise negative remainders. The SEMAPRAX code extracts a low byte using a
normalized signed remainder. Its repeated division rounds down for negative
values, exposing the same two's-complement bytes. Checked contracts state
both the claimed prefix and the unequal next byte.

A separate body intentionally returns zero for `(0, 256)`. Its correct
answer is one. The script first checks and runs that body with the weak
contract, requiring the returned zero. It checks the same body with the
strengthened contract, then requires execution to fail specifically on a
postcondition, without publishing a value. The [bit-vector
model](../../../scripts/graph_review/PREFIX-EIGHT.md) addresses the universal
mathematical claim separately.
