# Inspect the host interface of a Core Wasm file

Use `wasm_surface.mjs` before wiring a module to a host. It checks the
actual binary with `WebAssembly.validate`, reads its declared interface
and optionally compares a second binary. It never instantiates the
module, resolves imports, opens adjacent bindings or runs a start
function. The script runs separately from the compiler.

## Use

Run from the repository root with Node 24 on a POSIX host. `SPX` is a
trusted compiler path and `SCRATCH` is a private working directory.
Use distinct empty output directories for these
[scalar export builds](../../docs/WASM-SCALAR-EXPORTS-V1.md).

```sh
tool=scripts/target_review/wasm_surface.mjs
"$SPX" build examples/calculator.spx --target web \
  --export calculator.add -o "$SCRATCH/one"
"$SPX" build examples/calculator.spx --target web \
  --export calculator.add --export calculator.multiply -o "$SCRATCH/two"
one="$SCRATCH/one/app.wasm"
two="$SCRATCH/two/app.wasm"
node "$tool" --no-start "$one" > "$SCRATCH/inventory.json"
node "$tool" --no-start --verify "$SCRATCH/inventory.json" "$one"
node "$tool" --baseline "$one" --compact --max-bytes 512 "$two"
```

The last command returns 1 for the added export. The reviewer checks
**exact interface equality**. Even an additive change requires review.
For a stricter host, add `--no-imports`. The calculator requires arithmetic
and contract helpers from `env`, so that policy refuses it. An import
lists a requirement for linking. It says nothing about reachability,
host permissions, or what an implementation actually does.

## Read the decision

- Exit 0 means the policy passed, and when supplied, the baseline
  interface matched. Exit 1 carries a complete JSON decision for drift or
  policy denial. Both outputs include one trailing LF.
- `status` is `inventory` without a baseline, `identical` for matching
  file digests, `drift` for a changed interface and `bytes-only` for new
  bytes with the same reviewed interface. Changed executable code can
  be `bytes-only`. No result establishes behavioral equivalence.
- `changes` identifies independent differences in `imports`, `exports`,
  `tables`, `memories`, `globals` or `start`. `policy` captures the two
  requested restrictions. `denied` lists violations on the candidate
  independently of differences. An identical baseline can still fail.
- `semaprax.wasm-surface.v1` carries `prior` (null without a baseline) and
  `current`, each with a SHA-256 digest of file bytes, byte count and
  `surface`. The compact `semaprax.wasm-surface-summary.v1` keeps the
  decision, candidate counts, automatic start presence and SHA-256
  digest of the complete LF-terminated report. It omits arbitrary names.
- `--verify FILE` recomputes and compares the entire selected output
  byte for byte, using the same mode, policy and independently supplied
  artifacts. It never takes paths or instructions from a saved report.
  Passing replay of a denied decision still returns 1.
- Exit 2 writes a single refusal to stderr with no report. `usage`
  includes repeated flags or invalid limits. `read-failed`, `file-required`,
  `file-limit`, `unsupported-platform` and `input-drift` indicate input
  problems. `invalid-wasm` means the engine rejected the bytes.
  `unsupported-wasm` and `surface-limit` cover decoder restrictions.
  `report-limit` and `budget-exceeded` refuse oversized output.
  `replay-mismatch` means the receipt differs.

## What the decoder covers

Import order and duplicate names are preserved. Export names are
ordered by UTF-16 code unit. Names retain exact UTF-8 content, including
an initial byte-order mark. Each export has a resolved kind, wire type
and `from`. An imported re-export points to its zero-based slot in the
full import list, including other kinds. Local definitions have
`from: null`. Function params and results are resolved through the
function and type index spaces. Several source types such as `bool` and
`u8` share the `i32` wire type. Check the source-level contract separately.

Tables and memories include minimum and maximum element or 64 KiB page
counts, with `null` for an omitted maximum. All declared globals include
the value type and mutability. These inventories include private state.
`start` records the automatic start function index and import slot when
present. An exported function named `_start` alone has no automatic effect.
Function bodies, local export index changes that preserve type and
origin class, data, element segments and initializer values are covered
only by the file digest. An unchanged start index can point to new code.

The decoder accepts numeric scalar, `funcref` and `externref` interface
types, ordinary 32-bit unshared limits, function types and single
constant, `global.get`, `ref.null` or `ref.func` global initializers.
It rejects unsupported interface features such as shared memory, memory64,
SIMD signatures, tags, GC type groups and extended initializers. Engine
validation applies to the whole module, including instructions outside
this interface decoder. Validation depends on the selected Node engine.

Each explicit path must name a regular file, at most 1 MiB. Final symlinks
are refused. Inputs are reread before output, without a lock or atomic
snapshot guarantee. Use a trusted directory tree. Limits are 4,096
function types, 64 parameters and 64 results per type, 16,384 local
functions, 1,024 imports, 1,024 exports, 1,024 entries in each table,
memory or global declaration section and 1,024 UTF-8 bytes per interface
name. The full report must fit 1 MiB even for compact output. The compact
limit is 4,096 bytes. `--max-bytes N` lowers the selected ceiling including LF.

## Local examples and tests

The pinned [AiLangCore beta.58 SDK](../../benchmarks/cross-language-v1/ailangcore/README.md)
contains two distinct VM hosts. Inspect the extracted
`runtimes/wasm-wasi/aivm.wasm` and `runtimes/wasm-browser/aivm.wasm`
separately. The following counts are observations from Node 24.15.0 on
macOS ARM64. The calculator is an application module. The two VM
binaries are runtimes. Their sizes and requirements cannot establish
relative compiler efficiency.

| File | Imports | Exports | Memory min/max pages | Full / compact JSON bytes |
| --- | ---: | ---: | --- | ---: |
| Public `calculator.add` | 7 | 1 | no memory | 1,252 / 304 |
| AiVM WASI | 10 | 5 | 300 / 300 | 2,301 / 305 |
| AiVM browser | 51 | 22 | 317 / 317 | 9,171 / 306 |

Counts use the default inventory without policy flags. All three lacked
an automatic start section. The WASI VM exports `_start`. The browser
VM imports 44 `env` entries and seven `wasi_snapshot_preview1` entries.
Those names alone do not describe the browser adapter's capabilities.

Run the focused fixtures with `SPX` set to an absolute path and `TMPDIR`
on a private scratch volume. They exercise two real builds as well as
index changes, re-exports, hostile names, a trapping start, malformed code,
resource limits and replay.

```sh
node --test --test-concurrency=1 scripts/target_review/test_wasm_surface.mjs
```
