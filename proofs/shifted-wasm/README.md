# Checking one scalar Wasm export (#1013, #1019)

Run from this checkout with Python 3.11+, a previously built compiler, Lean
4.34.0 and Node. Supply absolute executable paths. The consumer uses a new
temporary directory for the build and proof.

```sh
python3 -I proofs/shifted-wasm/replay.py --compiler "$SPX" --lean "$LEAN" --node "$NODE" --controls
```

Add `--artifact /absolute/path/to/app.wasm` to require byte equality with a
supplied module. Its provenance must be established separately. The
[local receipt](local-replay.json) is a rebuild on one development host.

## What is checked

1. Pin the source, compiler graph revision, Lean template and existing
   scalar proof golden. Rebuild the module. Match the entire canonical
   envelope, including ordered imports, function signatures, global, export
   index and code length. Reject additional or trailing bytes.
2. Embed all 174 code payload bytes as numeric literals in Lean.
   `Shifted.exactCode` requires definitional equality with the encoding
   of three fixed function bodies. The kernel checks the source model
   against the block model and the explicit disposition for every signed
   i64 pair. Inputs in 0 through 1000 inclusive return their sum. All
   others select precondition failure 1. Only a successful scalar return
   publishes a value. Check the named theorem and axiom inventory including
   the two original source obligations.
3. Compare nine interpreter and Node observations. With `--controls`, change
   signedness, a bound, the arithmetic import index and the returned local
   separately. Each must fail the kernel equality check. Truncation, trailing
   bytes, a renamed import and a renamed export must fail envelope matching.

## Trust boundary

The correspondence between [Core Wasm instructions](https://www.w3.org/TR/2019/REC-wasm-core-1-20191205/)
and these hand-reviewed blocks remains an assumption. The wrapper resets
depth before one direct call. Imports must be synchronous and non-reentrant,
with checked addition and a terminating contract failure. The proof assumes
that the source formula reflects the checked declaration. It does not derive
that correspondence from arbitrary HIR or formalize a Wasm engine, JIT,
native lowering, or the host implementation. There is no memory output slot
in this profile. A release artifact, independent acquisition and a second
host remain outstanding. This experiment grants no publication authority.
