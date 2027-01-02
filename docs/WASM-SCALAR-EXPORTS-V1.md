# Public Wasm Scalar Exports v1

Status: implemented bounded public Core-Wasm and generated JavaScript/TypeScript
package profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).

Audience: language users, tool authors, and compiler contributors.

### Historical evidence record

This historical record applies only to its stated subjects and host scope. It
is not the current release evidence ceiling.

implemented as a bounded public Core-Wasm and generated JavaScript/
TypeScript package profile. Local executable evidence covers admission,
deterministic artifacts, Node consumption, status normalization, and stable-ID
rename preservation. Exact TypeScript 5.8.3 independently compiles the real
generated-declaration consumers for the direct, baseline Project, and
display-renamed Project packages. The
locked three-package Chromium loopback job is exact-head hosted green on Ubuntu
at the v0.2.0 tag commit `5f6fb9655fdec92c57ab71615cfd7bfa8cc76051`
in [job 100195950702](https://github.com/wavect/semaprax/actions/runs/33608662244/job/100195950702).
It authenticates and executes the direct, baseline Project, and display-renamed
Project fixtures with the pinned TypeScript compiler and real Chromium.



The Copy-scalar widening below carries local Node evidence only. That hosted
Chromium job predates it and exercises the `i64`/`bool` calculator fixtures, so
nothing here claims hosted browser execution of an `i32`, `u8`, `char`, `f32`,
or `f64` export. Those fixtures are unchanged and byte-identical across the
widening, so the job's existing green result still stands for what it covers.

A scalar function body can use [`f64_from_i64`](LANGUAGE-ERGONOMICS-V1.md#numeric-semantics).
The compiler lowers it to signed `f64.convert_i64_s` in the existing aggregate
emitter, rounding once to nearest with ties to even. This introduces no
host import or ABI conversion. Public exports still refuse the checked
inverse with `SPX-W116`. The [package regression](../scripts/test-package-float-conversion.py)
covers the signed endpoints and rounding across 2⁵³.

## Purpose and command

The profile makes selected SEMAPRAX scalar functions callable from an ordinary
JavaScript or TypeScript shell without adding source syntax or exposing every
compiled function:

```sh
semaprax build calculator.spx --target web \
  --export calculator.add \
  --export calculator.divide \
  -o calculator-web
```

Select functions by persistent declaration identity, not display name.
Renaming a function while keeping `@id("calculator.add")` therefore keeps its
generated API key and raw Wasm adapter symbol.

For an ID beginning with `-`, use `--export=<stable-id>` so the CLI can parse it
unambiguously. The ordinary separated spelling remains valid for all other IDs.

This is a build profile, not a package manager, Component Model interface, or
general JavaScript/TypeScript interoperability layer.

The [request tracker](../examples/request-web/README.md) uses the
generated TypeScript declarations in a browser and checks the package
revision against a module proof and a separate result uniqueness check.

## Admission

The complete emitted program must satisfy all of these conditions:

- 1–32 distinct selected functions, each with an explicit persistent ID;
- export IDs contain 1–128 bytes from lowercase ASCII `a-z`, `0-9`, `.`, `_`,
  and `-`;
- every selected function is monomorphic, and every function is effect-free;
- the program contains at most 256 monomorphic executable functions, and every
  function has an explicit persistent ID, apart from the two functions that
  [Record Invariants v1](RECORD-INVARIANTS-V1.md) derives for a record;
- parameters are 0–8 by-value Copy scalars, and results are Copy scalars, drawn
  from `i64`, `i32`, `u8`, `char`, `f32`, `f64`, and `bool` — the same widened
  surface the reference interpreter, `semaprax.abi-report.v1`, and the schema
  projections admit. `usize` is deliberately excluded: its width is a host fact
  rather than a public fact of this profile;
- no module permits, authored interfaces/imports, resources, borrowed/shared
  values, callbacks, or async. Authored aggregates are limited to the internal
  Copy records, classes and two-case variants below, or the exact reachable
  internal flat generic-owned-record composition below.
- a generic function may be called inside the module, in a program without
  authored types and maps, when each instance takes and returns Copy scalars and
  its body fits this profile; an instance counts toward the 256 functions;
- no implicit ABI fallback for an excluded declaration or expression.

### `match`, `Option` and `Result` inside a body

The body of a selected export, and any function it calls, may match on a scalar.
It may also build, match and unwrap with `?` an `Option` or `Result` whose
arguments are Copy scalars:

```text
@id("shop.part")
fn part(value: i64) -> i64
{
    match half(value) { Option::Some { value: part } => part, Option::None {} => 0, }
}
```

An internal function such as `half` may take and return such a value. The selected
export itself may not. Neither appears in the manifest or the bindings. This holds
with and without records in the program, but not beside a generic owned record. A
body may also use `usize` values, alone or as such an argument; only the
signature of a selected export excludes them.

### Authored two-case variants inside a body

An export or an internal function may construct and match a monomorphic Copy
variant by value. Exactly one case is empty and the other has one internal
scalar field. Either case may come first. The variant must be sized, contain no
resource and require no drop. Aggregate and owned payloads are excluded.

For example, a body can construct `Choice::Full { value: value }` and match it
against `Choice::Full { value: kept }` and `Choice::Empty {}`. Internal functions
can take and return `Choice`. A selected export still takes and returns only
public scalars. The tag and payload layout stay private to the module. This
profile does not combine with generic functions or generic owned records.

### Records and classes inside a body

A selected export, and any function it calls, may build and read records and
classes whose members are Copy scalars or other such records:

```text
@id("shop.total")
fn total(count: i64, price: i64) -> i64
{
    let line = Line { count: count, price: price };
    line.count * line.price
}
```

Admitted are record literals, updates with `with`, field reads and assignments,
record parameters and results of internal functions, class methods, inheritance
and `requires` clauses of a record. A `match` may take a scalar, such as a field
of the record, or the record itself. A violated clause is the ordinary contract
status of the call. The record never crosses the host boundary: the selected
export itself takes and returns scalars, and the manifest and the bindings name no
record. All types of one program must fit: these records do not combine with the
generic owned record below.

`main` belongs to the program unless the first selected export takes no parameter
and returns `i64`. So a use that is refused in `main` also refuses the package.

Each refusal names the use and a rewrite in its help text:

| Refused in an export or a function it reaches | Rewrite |
| --- | --- |
| record or variant parameter or result of the selected export | pass scalars and construct or match the value inside the body |
| authored variant outside the two-case profile | a scalar code, or a record of Copy scalars |
| record with a `string`, `Bytes` or other owned member | Copy scalar members |
| generic function, in a program with a record | concrete parameter types |

### Local text builders

A pure function with a scalar signature can bind an owned `string` locally.
For example, a loop may start with `let mut text = "";`, append with
`text = string_concat(text, "é");` and return `string_len(text)`. Three
iterations return six UTF-8 bytes. The same rule applies to a linked dependency
and to a project-local function. A literal used only as an operand does not
select this profile.

The body can use the basic string operations for concatenation, equality,
length, emptiness, prefix and substring checks and construction from scalar
values. A text parameter, borrowed view or text result still fails with
`SPX-W115`. Keep text local to one function or choose the appropriate
[text profile](#what-the-excluded-types-use-instead). Host I/O requires its
own profile.

The Web module uses bounded UTF-8 storage and the checked cleanup plan.
The generated TypeScript status union also covers `semaprax.runtime.v1`
codes 1 and 3 and `semaprax.allocation.v1` code 1. Growing a single text
past 16 MiB returns runtime code 3. The
[package tests](../scripts/test-package-publish.py) call the same instance
again after this failure and after division by zero with a live local text.

### Generic owned records inside a body

This internal-body admission is based on the exact reachable ResolvedProgram,
not source or dependency provenance. A body may compose the admitted flat
concrete generic owned-byte record internally while every callable and selected
adapter retains its existing value-scalar signature. The authored record,
template, instance and owner never enter a call boundary, public descriptor or
adapter signature. The focused cross-package evidence reaches this same
classifier through an independently replayed Subject-v3/Report-v2 dependency
whose exported interface is exactly `fn() -> i64`. Public scalar manifest,
descriptor, Wasm, JavaScript and TypeScript schema spellings and prior-program
bytes are unchanged; selecting a function with an aggregate in its
signature still fails with
`SPX-W115`.

Selection is canonicalized into bytewise stable-ID order. Duplicate, missing,
automatic, malformed, over-limit, aggregate, generic, resource, imported, or
effectful selections fail with the profile diagnostics `SPX-W115` or
`SPX-W116` before output creation.

### What the excluded types use instead

An exclusion here is a profile boundary, not an absence. `usize` and the owned
and borrowed data types reach a Wasm boundary through the profile built for
their ABI:

| type | carried by |
| --- | --- |
| `borrow str` parameter | the Public Borrowed Text Export Profile v1 |
| `borrow Slice<u8>` parameter, `usize` result | the Public Useful Data Export v1 scratch/status ABI |
| owned `Bytes` | [Public Owned Data API v1](PUBLIC-OWNED-DATA-API-V1.md) |
| owned `string` | [Public Owned UTF-8 API v1](PUBLIC-OWNED-UTF8-API-V1.md), and the [internal String Web profile](WASM-INTERNAL-STRINGS-WEB-V1.md) |

`usize` stays out of *this* profile because it is a checked semantic integer
with no public host width, and every sibling scalar widening excluded it for
the same reason; the useful-data profile can carry it as a result because that
ABI already fixes a width for its own transport. `tests/backend_type_parity.rs`
pins the exact per-profile answer, one probe shape per row, so a narrowing in
any of these profiles fails a gate rather than passing unnoticed.

The whole program must fit an admitted profile. Aggregate lowering uses an
out-pointer/status ABI and shadow-stack memory internally. The host sees
only direct scalar adapters.

## Wasm and binding ABI

The SDK facade exposes only the selected functions. Its loader may access
raw Wasm memory for aggregate storage, including local texts. The facade
exposes no memory, legacy `semaprax_main` or owned resource adapters. Successful String-free builds without `--export` whose
imports the generated loader supplies retain the unchanged legacy
`semaprax.web.v3` package and `semaprax_main` behavior.
A program with Strings but no record, class, variant, vector, map or
String-toolkit call takes the lowering of a program with them, whose String
imports the generated loader supplies. `emit_module` still gives it the separate
internal String import ABI. Beside an owned resource adapter it is refused with
`SPX-W116` before output creation.
Legacy Web builds also reject with `SPX-W131`, before output
creation, any module with an import outside the inventory the generated
loader links on the branch it selects: `env` functions from the checked
arithmetic, byte and String-toolkit set always, plus the owned-ABI imports only
when the package has owned exports.
For a program with a `Vec`, the builder adds `src/wasm/owned_vec_runtime.js` to
the loader. It serves both import families: the unversioned `env.spx_vec_*`
names of a program whose vectors hold only scalars or Copy records, and the
versioned names of a program with a `Vec<string>`, flat owned-leaf rows or
nested scalar vectors. It implements construction, push, length, capacity,
indexed reads and borrows, clone, replace, reserve, sort, explicit sort keys,
field uniqueness, scalar field updates, clear and consuming iteration, with the
element limits and `semaprax.vec.v1` status codes of the other engines, and
bounds live owned values as [below](#live-owned-values).

A module that imports `env.spx_box_new`, `spx_box_get`, `spx_box_into_inner` or
`spx_box_drop` gets a `Box` of one scalar: at most 4,096 live at once, with the
`semaprax.box.v1` status of the other engines beyond that.

A module that imports `env.spx_vec_record_push_v2`, `spx_iter_bytes_*`,
`spx_iter_record_*` or `spx_box_*_v2` also gets `src/wasm/declared_owners.cjs`, as
`semaprax test --target wasm` does: vectors of at most 4,096 records with two
`Bytes` fields and one scalar field, the consuming iterators over those and
over `Vec<Bytes>`, and a `Box` that owns `Bytes`.

The message of `SPX-W131` names the import.

### Live owned values

The loader holds each live `string`, `Bytes`, `Map` and `Set` value of a
program, including compiler temporaries, and bounds how many exist at once. The
build derives both numbers:

| Program can hold | Limit |
| --- | --- |
| up to 16 `string` and `Bytes` values, or 64 with `string_format` | 16, or 64 |
| more of them | the derived number, at most 65,536, and 64 MiB of payload together |
| a `Vec` | 65,536, and 64 MiB of payload together |
| up to 16 maps and sets | 16 |
| more maps and sets | the derived number, at most 65,536, and 1,048,576 entries together |

A program that fits 16 or 64 keeps the unchanged loader. Text inside maps and
sets has its own bound of 64 MiB in every package.

For a map or set held by the JavaScript host, the loader tracks the UTF-8 bytes
of live keys and values per owner. A transfer from module memory carries the
validated total. Insertion, replacement and removal update the charge on success.
Dropping a host owner releases that total without traversing its entries. This
bounds the work of host quota accounting only. Moving entries to the host,
releasing module storage and JavaScript garbage collection have separate costs.

The derived number adds the owners of every function on the longest call path,
or takes 256 times the widest function when functions call each other in a
cycle, because 256 is the call-depth limit of every engine. A program with more
than 256 function values and closures gets the ceiling of 65,536.

The ceiling and the payload bounds can still stop a program at run time, and
`build` cannot tell from the source whether it reaches them. The errors are:

- `SEMAPRAX owned Bytes live entry limit exceeded` and `live byte limit exceeded`;
- `SEMAPRAX collection arena exhausted`, `collection entry limit exceeded` and
  `collection byte arena exhausted`.

The options `maxOwnedByteEntries`, `maxOwnedCollections` and
`maxOwnedCollectionBytes` of `instantiateBytes(bytes, options)` lower a limit
and never raise it. Wasm releases values at the same points as native C11;
moving work into a helper function keeps fewer alive.

### Memory of the module

A module that holds texts, maps or vectors in its own memory starts with 6 to 13
pages of 64 KiB and grows as values need
room. Its memory declares a maximum of
8,475 pages (555,417,600 bytes, 530 MiB): 16 MiB for texts and maps, 512 MiB for
vectors, and the tables. The table of texts starts with 2,048
entries. When three quarters of them are in use and a new text finds none at its place,
the module makes a table with 8 times as many and moves the texts there. The largest
has 1,048,576 entries in 16 MiB and room for at least 786,432 texts.

The option `maxMemoryBytes` of `instantiateBytes(bytes, options)` lowers where it
stops, from 1 to 555,417,600 bytes; the default is that maximum. Any other value
throws `RangeError: invalid SEMAPRAX memory-byte limit`. Neither the module nor
the loader asks for a page above the cap. A cap below the size at the start stops
all growth but does not shrink the memory.

A value that finds no room stays with the loader, as every value did before the
module held any, and the program goes on with the same result. It then runs slower,
because each access to such a value is a host call. The same happens when the engine
refuses to grow the memory. The cap bounds the memory of the module, not what the
loader holds; the limits above bound that. A package without such values ignores it: its
memory has a fixed size.

A maximum is not an allocation. The JavaScript API allows up to 65,536 pages and
lets an engine run out of resources below that, with a `RangeError` or a failed
growth. By their sources, read in December 2026 and not run in a browser:

| Engine | What a declared maximum of 530 MiB does |
| --- | --- |
| V8 (Chrome, Edge, Node.js) | With guard regions it reserves a fixed range of addresses whatever the maximum. Without them it reserves the maximum, and if that fails tries three smaller ones and then the initial size. It commits the initial pages only. |
| SpiderMonkey (Firefox) | Reserves addresses for the maximum and a guard. A 32-bit build lowers a maximum above 1 GiB, which this one is not. |
| JavaScriptCore (Safari) | Allocates the initial pages. The maximum is a check at growth, which may copy the memory. |

So a 32-bit browser with little free address space is where instantiation could fail,
and `maxMemoryBytes` does not change that, because the maximum is part of the module.

Aggregate String builds use the private carrier adapter specified by
[owned String variants v1](OWNED-STRING-VARIANTS-V1.md).
The separate explicit [internal String Web profile](WASM-INTERNAL-STRINGS-WEB-V1.md)
does not change this scalar profile's admission or bytes.

Each raw adapter name is `spx_scalar_` followed by lowercase hexadecimal for
the exact stable-ID bytes. This injective spelling is independent of source
names, declaration order, and the other selected exports.

An adapter's Core-Wasm signature is exactly the value-type lowering its
monomorphic callee already uses, so no conversion happens at the boundary:
`i64` rides `i64`, `f32` rides `f32`, `f64` rides `f64`, and `bool`, `i32`,
`u8`, and `char` ride `i32`. Where that lane is wider than the SEMAPRAX type,
the adapter traps rather than truncating: a `bool` outside `{0, 1}`, a `u8`
outside `0..=255`, and a `char` that is not a Unicode scalar value — above
`0x10FFFF`, negative, or a UTF-16 surrogate in `0xD800..=0xDFFF` — reach
`unreachable` before the verified body runs. `i64`, `i32`, `f32`, and `f64`
occupy their value type exactly and carry no check. Result values are checked
the same way on the way out.

Generated JavaScript admits exactly one host representation per scalar and
throws a `TypeError` for anything else. It never truncates, rounds, or wraps:

| SEMAPRAX | JavaScript / TypeScript | admitted values |
| --- | --- | --- |
| `i64` | `bigint` | `-(2**63) ..= 2**63 - 1` |
| `i32` | `number` | integers `-2147483648 ..= 2147483647` |
| `u8` | `number` | integers `0 ..= 255` |
| `char` | `number` | Unicode scalar values: integers `0 ..= 0x10FFFF`, excluding `0xD800..=0xDFFF` |
| `f32` | `number` | `NaN`, or a value with `Math.fround(v) === v` |
| `f64` | `number` | every `number`, `NaN` and infinities included |
| `bool` | `boolean` | `true`, `false` |

Pass `char` as a numeric Unicode scalar value, not a one-character string.
This numeric profile defines no string ABI. An `f32` argument must already be
exactly representable; write `Math.fround(x)` at the call site when narrowing
is intended. The boundary never narrows silently. Results use the same
representations and are checked again before leaving the facade.

A generated facade carries only the guards for the scalars its package
projects, so an `i64`/`bool` package renders the same bytes it always has.

The generated facade exposes a frozen, null-prototype `functions` map plus
`call(stableId, ...arguments)`. Calls return a closed discriminated result:

```ts
type ScalarResult<T> =
  | Readonly<{ ok: true; value: T }>
  | Readonly<{ ok: false; status: ScalarStatus }>;
```

Checked failures use `semaprax.status.v1`. Arithmetic cases preserve the
repository-wide codes: addition overflow 1, subtraction overflow 2,
multiplication overflow 3, division by zero 4, signed division overflow 5,
remainder by zero 6, signed remainder overflow 7, and negation overflow 8.
Contract precondition and postcondition failures use
`semaprax.contract.v1` codes 1 and 2. Only the runtime's private branded
semantic failure is normalized; an unknown JavaScript exception, missing raw
adapter, or Wasm trap remains an out-of-band failure rather than being
misreported as a language status.

The ordinary scalar emitter raises checked `i32`, `u8`, and `usize` failures
through the same typed arithmetic imports. Its inline guards use canonical
failing operands and retain `unreachable` only as a fail-closed fallback for a
raw host that violates an import contract by returning. Narrow arithmetic is
therefore never exposed as an unclassified Wasm trap by the generated runtime.

Every exported function, and every function it can reach, also carries
call-depth admission (issue #293 P2-2): a private live-frame counter global,
incremented at each function's entry before its own preconditions and
decremented on its one normal-return path. A
[self tail call](SELF-TAIL-CALLS-V1.md) reuses its frame. A call one frame past the fixed
ceiling (256, identical to the interpreter's `MAX_CALL_DEPTH` and the native
C11 backend's `SPX_MAX_CALL_DEPTH`) calls `spx_contract_fail` with the same
wire value the aggregate builder's own call-depth admission uses, then traps
with `unreachable` as the fail-closed fallback. The runtime normalizes that
call to `semaprax.runtime.v1` code 1 -- the identical status the native C11
backend reports for the same refusal -- rather than an unclassified Wasm
trap.

Because that trap does not discard the module instance -- production host
glue catches exactly this class of failure and keeps calling the same
instance afterward -- every genuine external entry (each selected export,
never an internal call between program functions) resets the live-frame
counter to zero as the first thing it does. A trapped call therefore cannot
leave a later, unrelated call on the same instance refused at a phantom
depth.

## Package and integrity binding

The destination must not exist and its parent directory must already exist.
The caller must exclusively control that parent and the new output tree for the
whole publication. Concurrent same-authority rename, replacement, insertion,
deletion, symlink/reparse creation, or byte mutation is outside this v1 threat
model. Admission and rendering finish before the directory is created.
Publication rejects symlink/reparse parents and children, retains parent and
destination identities, performs every fixed-name write with create-new,
rebinds both identities, and immediately replays the exact inventory and bytes
before success. Failure cleanup first reauthenticates both identities, removes
only expected-name regular files whose bytes still match the rendered bytes,
and never recursively deletes a directory. This path-based trusted-parent
protocol is not a lock and is not hostile-concurrent-writer evidence. The
profile writes this exact inventory:

- `app.wasm`
- `semaprax.js`
- `semaprax.bindings.js`
- `semaprax.bindings.d.ts`
- `semaprax.scalar-exports.json`
- `package.json`
- `index.html`

`semaprax.scalar-exports.json` uses `semaprax.web.v4` and contains the module,
Graph revision, an empty capability set, ordered scalar ABI facts, and exact
SHA-256 digests for all six non-manifest artifacts. The generated runtime embeds the exact Wasm digest,
copies caller-provided bytes, authenticates them with Web Crypto before
instantiation, and rejects substitution.

These digests bind artifacts when the generated runtime or manifest is already
trusted. They are not signatures, provenance, reproducible-toolchain proof,
sandboxing, or authority.

## Rename and compatibility contract

For a semantic rename that preserves the declaration's explicit stable ID and
behavior:

- the JavaScript API key and raw Wasm adapter name remain unchanged;
- the TypeScript call signature remains unchanged;
- the function remains callable through the same stable-ID key;
- source display names are not part of the public scalar ABI;
- the Graph revision and its containing manifest are expected to change.

The v1 manifest and bindings are pre-1.0 public formats. Any incompatible
change requires a schema/profile version bump, migration note, and preservation
test for legacy web v3 output.

## Evidence gate and nonclaims

Promotion requires:

- exact positive multi-export `i64`/`bool` calls and boundary values;
- for the widened Copy scalars, exact positive calls and range endpoints, mixed
  signatures, adapter reuse of the callee's interned Core-Wasm type, and
  trapping raw adapters for out-of-range `u8`, non-scalar-value `char`, and
  non-canonical `bool`, executed under Node
  (`scripts/verify-wasm-scalar-widening.mjs`);
- byte-identical Wasm, JavaScript, TypeScript, manifest, WIT, and digests for
  every `i64`/`bool` program the profile already admitted;
- all eight arithmetic cases plus precondition and postcondition failures;
- wrong type/count, unknown ID, duplicate selection, and every excluded shape;
- exact Wasm export/type inventory with no legacy or unselected export;
- deterministic double build, canonical manifest replay, artifact-digest
  mutation rejection, and fresh/no-clobber output behavior;
- an actual stable-ID semantic rename followed by byte/API/behavior checks;
- native/Core-Wasm scalar outcome and status equivalence;
- generated JavaScript execution under Node;
- strict compilation of a generated-declaration consumer with a pinned
  TypeScript compiler;
- the exact-three Chromium loopback calculator interaction in
  `platform-tests/wasm-scalar-browser-v1` (one worker, no retries), with
  canonical manifests, exact inventories and digests, empty capabilities,
  exact six-function ABI, known-answer baseline/renamed Project subjects, and
  byte-identical six-artifact output across that display rename;
- formatting, strict Clippy, Rust 1.85, package/source locks, the full hosted
  Ubuntu/macOS/Windows matrix, and independent security review.

The exact-head hosted Chromium/TypeScript job proves the generated direct,
baseline Project, and display-renamed Project calculator packages under one
pinned browser on Ubuntu loopback. This evidence
does not establish general browser-SDK compatibility, multi-engine conformance,
external-network behavior, or production-browser compatibility. It also claims
no Components, WIT, npm
publication, dependency resolution, imports/capabilities, resources,
aggregates, strings, typed arrays, promises, callbacks, async, workers,
cross-realm identity, CSP generation, SSR/hydration, UI dialect, provenance,
signing, or production readiness. The internal-body profile is not an aggregate
package or public ABI; its admitted cross-package fixture has hosted-green release evidence while
retaining scalar-only public signatures.

### Authenticated lexical completion expressions

After complete independent HIR validation, the scalar expression admission walk
accepts Value/Never only for lexical exits and their Block/If completion carriers.
This is reachability metadata, not a public scalar type. Never remains excluded
from scalar signatures, binding storage and the ABI; ordinary literals forged to
Never and ownership-bearing completion remain rejected by full HIR validation.
The original terminated-guard persisted Project/native/Wasm owner remains the
runtime acceptance control. The new scalar export completion/forgery body is
source-authored and unexecuted; it does not broaden aggregate or loan admission.
