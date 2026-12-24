# Checking one scalar Wasm export (#1013, #1019)

Run from this checkout with Python 3.11+, a previously built compiler, Lean
4.34.0 and Node. Supply absolute executable paths. The consumer uses a new
temporary directory for the build and proof.

```sh
python3 -I proofs/shifted-wasm/replay.py --compiler "$SPX" --lean "$LEAN" --node "$NODE" --controls --certify
```

The proof covers the module in which `a + b` is a call of the host import. Later
compilers emit it only with `--certify` and compute the sum inline otherwise;
nothing here covers those bytes. Omit `--certify` for the v0.10.1 release, which
has no such option and emits this module by default.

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
   signedness, a bound, the arithmetic import index, the returned local
   and the point at which the scalar returns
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
in this profile. This experiment grants no publication authority.

## Released compiler and offline replay

The [Linux job](https://github.com/wavect/semaprax/actions/runs/50524912733)
at `8eebf5e6f` independently acquired the x86-64 Linux v0.10.1 compiler.
The [macOS receipt](consumer-darwin.json) uses the arm64 archive of that
same release. The [Linux receipt](consumer-linux.json) was produced in a
new network namespace without credentials or a producer cache. The release
asset is the compiler. This branch distributes the separate scalar module
as [hex bytes](shifted.wasm.hex), the [inventory](inventory.json) and its
inputs. The compiler release does not distribute this new proof.

Both used the release tag and source commit, verified archive digest,
attestation bundle, pinned root snapshot and GitHub signer workflow. The
workflow rejects self-hosted builders. The two compiler binaries regenerated
the same checked graph, module, ABI, adapter files and Lean document.
All nine ordered observations agreed. Lean took 597475667 ns on arm64
Darwin and 918066924 ns on x86-64 Linux. These samples include startup.
No cross-host speed comparison follows.

Provision the pinned archive in an empty directory on a supported host
with GitHub CLI access. Keep the release root and commit pins under
independent review. A failed verification aborts before extraction.

```sh
mkdir "$WORK/release"
proofs/shifted-wasm/provision-release.sh "$WORK/release"
python3 -I proofs/shifted-wasm/consume.py --create --pack "$WORK/pack"
cp proofs/shifted-wasm/consume.py "$WORK/"
```

With Lean 4.34.0 and Node provisioned, the following single command works
outside the checkout. Select the consumer independently of the submitted
pack. Its fixed inventory digest binds the expected property and inputs.

```sh
python3 -I "$WORK/consume.py" --pack "$WORK/pack" --compiler "$WORK/release/semaprax" --lean "$LEAN" --node "$NODE" --controls
```

The consumer checks the closed file set, rejects extra producer files and
re-creates an empty directory for each run. Nine corrupt packs exercise
edited and rehashed proof, module, source golden and adapter inputs,
profile drift, stale subject, incomplete inventory, missing axiom report
and cache contamination. The additional five code changes are independently
validated as well-formed Wasm by Node before Lean must reject each one.

The ABI admits exactly two i64 arguments and a single i64 return. No
memory, table, start function, capability or caller-supplied output pointer
is admitted. Function 8 is the unexported zero main. Index 9 resets depth
and calls 7, which has two temporary i64 locals. The seven imports in
order are add, sub, mul, div, rem, neg and contract_fail. Only add and
contract_fail are reached. Depth starts at zero and rises once. The only
reachable failure under the model is contract status 1. Success requires
the postcondition before returning the selected local. There are no loops,
indirect calls or recursive edges. The earlier unexported certificate
fixture still reports recorded-only proof without a kernel and refuses
changed bytes and stale source with SPX-Z112.
