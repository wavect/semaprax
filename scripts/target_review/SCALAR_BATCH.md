# Run a batch of public scalar calls

Use `scalar_batch.mjs` to call a single selected public export repeatedly.
Node loads the generated binding once and the binding instantiates one
Wasm instance per request. All calls use that same instance in order.

**Trust the directory before running.** The selected package contains
executable JavaScript, with the privileges of this Node process. Choose
a trusted toolchain and a private, stable package tree. Digests detect
drift against a trusted manifest. They cannot authenticate a publisher,
sandbox code or protect against an attacker replacing the package.
For a read-only review of a binary use the
[Core Wasm interface reviewer](WASM_SURFACE.md).

## Example

Run from the repository root with Node 24 on a POSIX host. Set `SPX` to
the trusted compiler and `SCRATCH` to a private directory. The output
package directory must be new.

```sh
tool=scripts/target_review/scalar_batch.mjs
package="$SCRATCH/add"
"$SPX" build examples/calculator.spx --target web --export calculator.add -o "$package"
printf '%s\n' '["calculator.add",[["19","23"],["1","-1"]]]' > "$SCRATCH/args"
node "$tool" "$package" < "$SCRATCH/args" > "$SCRATCH/reply"
node "$tool" "$package" --verify "$SCRATCH/reply" --max-bytes 512 < "$SCRATCH/args"
```

The result vector is `["42","0"]`. Replaying a receipt executes the calls
again. Neither stdin nor a saved reply can select executable paths.

## Protocol

Send a single compact JSON array `[stableID,rows]` to stdin and close it.
Use the exact UTF-8 bytes from `JSON.stringify` with an optional single
LF. No surrounding spaces, BOM, extra frames or CRLF are accepted. Input
and output are each at most 65,536 bytes including any LF. The optional
`--max-bytes N` lowers the response budget. It accepts a canonical
positive decimal integer through 65536. Use different paths for the
saved reply and stdout.

Choose 1–256 argument arrays with exact arity, including empty arrays
for zero-argument functions. The selected ID determines every wire
type from the [public scalar ABI](../../docs/WASM-SCALAR-EXPORTS-V1.md).

| SEMAPRAX | Canonical JSON argument and successful result |
| --- | --- |
| `bool` | `true` or `false` |
| `i64` | Decimal string from `"-9223372036854775808"` to `"9223372036854775807"` |
| `i32` | Integer from −2147483648 to 2147483647 |
| `u8` | Integer from 0 to 255 |
| `char` | Unicode scalar integer from 0 to 1114111 excluding 55296–57343 |
| `f32` | Eight lowercase hex digits in a string, most significant byte first |
| `f64` | Sixteen lowercase hex digits in a string, most significant byte first |

Integers have no negative zero, leading zeroes, plus sign, fraction
or exponent. The float encoding carries IEEE 754 bits to preserve
negative zero, infinities and subnormals without JSON number rounding.
For instance `"80000000"` represents f32 negative zero and
`"3ff0000000000000"` represents f64 one. Use `"7fc00000"` for f32
NaN and `"7ff8000000000000"` for f64 NaN. The host rejects other NaN
inputs and normalizes NaN results because JavaScript and Wasm can change
their payloads. Types have no implicit conversion.

The LF-terminated `semaprax.scalar-batch.v1` response records `request`
as the SHA-256 digest of exact stdin bytes, `package` as the digest of
the exact scalar manifest, and `results` in original row order. Digests
use `sha256:` and lowercase hexadecimal. Scalars follow the same rules
in both directions. Each semantic failure is a tuple
`[domain_id,code]` from `semaprax.status.v1`. For example, using the
[recursive sum](../../proofs/darwin-sum/sum.spx), a request of
`["lib.down",[["0"],["64"],["-1"],["256"],["255"]]]` returned

```json
["0","2080",["semaprax.contract.v1",1],["semaprax.runtime.v1",1],"32640"]
```

The vector shows that a precondition failure and then call-depth
exhaustion left the next valid call usable. The generated runtime
distinguishes checked failures from raw traps.

- Exit 0 means every call succeeded.
- Exit 1 carries all results, including one or more semantic failures.
- Exit 2 publishes no report. A single refusal goes to stderr. Examples
  include `request-invalid`, `request-limit`, `unknown-export`,
  `arity-invalid`, `argument-invalid`, `package-invalid`,
  `artifact-mismatch`, `binding-refused`, `replay-mismatch` and
  `budget-exceeded`. Unexpected exceptions or traps stop the batch.

All arguments are checked before instantiation. The budget limits
publication and does not limit execution time. Verification compares
both digests before instantiation and every reply byte after execution.
A verified semantic failure still exits 1.

## Package boundary and focused tests

Use a direct [public scalar web build](../../docs/WASM-SCALAR-EXPORTS-V1.md)
with the exact seven-file inventory and compact `semaprax.web.v4`
manifest. Project manifests and arbitrary package layouts are excluded.
The host checks the capability-free manifest, ordered stable IDs,
raw adapter names, signatures, all six artifact digests and the binding's
export list. Only fixed local filenames are opened. The manifest is
limited to 65,536 bytes and each other artifact to 1 MiB. The package
directory and final file components must be real directories and
regular files respectively. The generated runtime authenticates the
provided Wasm bytes before instantiation. The host checks the package
again before publishing. There is no lock against concurrent changes.

With `SPX` absolute and `TMPDIR` on a private scratch volume, run

```sh
node --test --test-concurrency=1 scripts/target_review/test_scalar_batch.mjs
```
