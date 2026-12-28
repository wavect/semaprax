# Checked scalar Wasm files

The [writer](Whole.lean) starts with an indexed Kernel-0 table and
produces a complete Core Wasm file or refuses. It never uses the
decoder to choose bytes. The general theorems are independent of
the example programs.

| Theorem | Required evidence | Conclusion |
| --- | --- | --- |
| `roundTrip` | Successful instruction serialization | The reader consumes exactly those operations and the requested terminator, leaving an arbitrary suffix intact. |
| `sectionRead` | Successful code-section serialization | Section 10 recovers the ordered locals and code of every body. |
| `encodeRead` | Successful image serialization | The independent decoder returns the entire original image. |
| `compileRead` | Successful source compilation | The table passed admission and the file decodes to the image constructed from that table. |
| `compiled` | Successful compilation and checked rank | A finite source evaluation and source steps exist. Execution of those bytes eventually matches the result or arithmetic fault at every incoming depth. |

The condition on the writer matters. This is a partial compiler. It
can refuse because a length, index or depth exceeds a bound, the
image fails static validation, or serialization runs out of fuel.
The general proof does not claim that every typed program serializes.
The [resource theorem](../total/README.md) gives sufficient conditions
under which admission guarantees a file.

## Check a module without the compiler

```sh
semaprax build difference.spx --target wasm --certify -o web
python3 -I -B certificate.py --module web/app.wasm \
  --receipt web/app.wasm.receipt.json --lean "$LEAN" --scratch "$SCRATCH"
```

The toolchain also accepts an explicit Python executable. Give absolute
paths for Python, Lean and the scratch directory. `explain` reads the claim
without executing any checker.

```sh
semaprax certificate explain web/app.wasm
semaprax certificate verify web/app.wasm --python "$PYTHON" \
  --checker certificate.py --lean "$LEAN" --scratch "$SCRATCH" --source difference.spx
```

`--certify` writes `app.wasm.receipt.json` beside the module. The receipt has the
digest of the module, the canonical source, its graph and one row for each
export. It is a claim: the build runs no proof.
[Wasm Kernel Receipt v1](../../../docs/WASM-KERNEL-RECEIPT-V1.md) states both formats
and the trusted base.

[certificate.py](certificate.py) needs the module, the receipt, Lean 4.34.0 and
this directory tree, but neither SEMAPRAX nor Node. It trusts nothing in the
receipt. Lean checks that the functions read from the graph render to the source
(`printed`) and compile to exactly the bytes of the module (`exactFile`), and
derives the result of the entry for a checked call rank (`compiled`). So the
report says that this file computes what this source means, with the assumptions
of the [other checks](#how-the-proof-reaches-bytes) about the host arithmetic and
the engine. Compare the source in the receipt with your own: `--source mine.spx`
refuses unless both are the same canonical text.

The report answers two questions apart from each other. **What do these exact bytes
compute?** That is `claim`: the text whose meaning is proved, the scope (the entry
without arguments, or each certified export with every argument), that the run ends, the failure codes that the theorem covers,
and what is assumed. **Is that the program I wrote?** That is `source.compared`:
`matches` with `--source`, else `not compared`. Inside the profile no link between
the source text and the bytes is left to the compiler.

`--replay LEANCHECKER` compiles the proof and lets the `leanchecker` of the same Lean
release check every declaration again in an empty environment, with those of the
Lean library and without the elaborator. `lean.replayed` says so, and `lean.axioms` lists the axioms used; any other than `propext`,
`Classical.choice` and `Quot.sound` is refused. A receipt holds data only. It cannot
bring Lean code: names must match a fixed pattern before they reach the proof file.

| Exit | Meaning |
| ---: | --- |
| 0 | Every export is `certified`. |
| 3 | The receipt fits the module, but an export is `uncertified`, with a reason. The others are `certified`. |
| 1 | Refused: another module, a changed receipt, or a proof that fails. Nothing is on standard output. |

The first profile has `i64` and `bool`, no effects, loops or recursion. Functions can have
[contracts](../README.md#contracts). If the entry is the only export and the whole file
is in the profile, the proof covers the complete file. Otherwise
[Entries.lean](Entries.lean) has a theorem for each export whose function and callees
are in the profile, for every argument list, and the other exports get a reason:

```sh
semaprax build modules.spx --target wasm --certify -o web \
  --export app.distance --export app.mean --export app.near
```

The [floating-point profile](../float/README.md) checks one exported
binary operation on two `f64` parameters alongside a literal integer `main`.
Its theorem assumes that the engine implements the selected operation.

[modules.spx](modules.spx) has an `f64` in `sum`, so `mean`, which calls it,
is `uncertified`. The two other exports are `certified`. The receipt guide
lists [what this theorem needs from the other functions](../../../docs/WASM-KERNEL-RECEIPT-V1.md#single-exports).

The independent checker also covers [one record projection](../../../docs/WASM-KERNEL-RECEIPT-V1.md#one-copy-projection)
and [three constructor matches](../../../docs/WASM-KERNEL-RECEIPT-V1.md#three-closed-matches)
that use a private page of memory. Each requires an exact source, graph
and instruction layout. The build leaves the receipt `uncertified` until
an independent check establishes the result for a fresh call.

The [two closed entry functions](../../../docs/WASM-KERNEL-RECEIPT-V1.md#two-closed-entry-functions)
cover a four-byte literal and a singleton list. The literal verdict leaves
the exported memory uncertified (exit 3). The list verdict covers growth
and denial through the failure import. General text, list and memory reuse
proofs remain open.

[statements.spx](statements.spx) has the forms of the second profile: assignments,
loops, early exits, recursion and self tail calls. Prints belong to it as well. Its theorem in
[Statements.lean](Statements.lean) is about each run that ends in the source. The report
says for each export whether the end is proved:

```sh
semaprax build statements.spx --target wasm --certify -o web \
  --export app.power --export app.gcd --export app.fib
```

`app.power` has a `for`, so its row has `"ends":"proved"`. For the `while` in `app.gcd`
and the recursion in `app.fib` it is `"not claimed"`, and `app.fib` has
`"depth_limit":"can be reached"`. `app.total` ends in a call of itself, which the module
runs as a loop: `"not claimed"` and `"not reached"`. The document has
[the exact statements](../../../docs/WASM-KERNEL-RECEIPT-V1.md#assignments-loops-early-exits-prints-and-recursion).

### A loop that must leave on its first turn

[one-turn.spx](one-turn.spx) exercises both forms of early exit for
[#3067](https://github.com/wavect/semaprax/issues/3067).

```sh
semaprax build one-turn.spx --target wasm --certify -o web \
  --export app.bump --export app.early
python3 -I -B certificate.py --module web/app.wasm \
  --receipt web/app.wasm.receipt.json --source one-turn.spx \
  --lean "$LEAN" --scratch "$SCRATCH"
```

The `ends` proof covers a false guard, a fault in either the guard
or the body, and a body that succeeds with a break or return. In
[Statements.lean](Statements.lean), `oneTurnStops` checks the last case
against the source evaluator for every fuel value. `talkEnds` uses that
fact to eliminate the two back edges, fallthrough and continue. A break
resumes with the updated outer bindings and a return propagates its value.
The existing agreement theorem still compares outputs and failure codes.

`Statements.test_while_exits_on_the_first_turn` requests both proofs, then
changes the constant in `answer < 61` to 60, updates the receipt digest and
requires refusal. The checker prints and checks the axioms of
`Bridge.Statements.ends` and the generated per-export theorems.
`Statements.test_a_loop_cannot_claim_that_it_ends` still forces a dishonest
claim about `gcd` and requires Lean to reject it.

A plain build computes `i64` arithmetic inside the module (#2996). `--certify`
emits every operation as a call of its host import instead. The checked source
model has that form only, so the receipt and the checks below need `--certify`.
Such a module is slower. The [corpus replay](../README.md#inline-arithmetic)
proves plain modules against the same source.

Set `SPX`, `LEAN` and `SCRATCH` to absolute paths. Set `LEANCHECKER` to the
executable beside Lean 4.34.0 to include independent replay in the regression.

```sh
SPX="$SPX" LEAN="$LEAN" SCRATCH="$SCRATCH" python3 -I -B test_certificate.py -v
```

### A faithful translation can preserve a weak promise

The [guard example](../../../scripts/graph_review/AGAINST.md#can-an-ensures-guard-hide-a-bad-result)
keeps `copy(7)` returning a constant zero in the body. Under `requires x >= 0`,
`ensures x >= 0 || result == x` accepts zero. Changing the guard to `x < 0`
must give `semaprax.contract.v1` code 2. Both faithful translations should
certify. The regression checks each original source with `--source` and
observes both Web packages with Node. Set `NODE` to an absolute executable
path or make `node` available on PATH.

```sh
python3 -IB test_certificate.py Certificate.test_a_weaker_guard_cannot_replace_the_certified_postcondition -v
```

The modules must differ only at the signed comparison opcode. Substituting
the weak module (`i64.ge_s`) under the strong source and graph (`i64.lt_s`)
must fail even with a refreshed module length and digest. This checks one
pair of translations. The proof covers preservation of the specified
behavior, including failure. It gives no guarantee that the chosen promise
captures what the caller needs.

### An increasing i64 counter

[Counter example](counter.spx) pairs a counter that increases with one
that can stay still. The check requires the innermost binding
on all three occurrences of `x` in `while x < K { x += 1; }`, an i64
literal `K`, and exactly that assignment. The enclosing `for` protections
still apply. `counterTurns` uses the nonnegative part of `K - x` in
mathematical integers. On a true test, `x + 1` fits i64 and decreases
that distance by one. On a false test the continuation runs immediately.
No practical time limit follows from this measure.

`Statements.test_counter_distance_must_decrease` asks for `Ends` on
`app.climb` and only agreement on each ending run of `app.stuck`.
It changes 57 to 56 in the code and refreshes the digest before checking
refusal. The Lean examples also reject an increment of zero, changing
another binding or changing a protected slot. Checking those examples
with the library alone does not check the module or its receipt. To
verify the source and artifact together, use the commands below.

```sh
semaprax build counter.spx --target wasm --certify -o web \
  --export app.climb --export app.stuck
python3 -I -B certificate.py --module web/app.wasm \
  --receipt web/app.wasm.receipt.json --source counter.spx \
  --lean "$LEAN" --scratch "$SCRATCH"
```

## Verify another file

Use absolute paths to a trusted SEMAPRAX compiler, Node executable,
Lean 4.34.0 and private scratch directory. Run one command at a time
from this directory. The [example](difference.spx) computes
`distance(distance(65, 130), 193)` and returns 128.

```sh
python3 -I -B verify.py --compiler "$SPX" --lean "$LEAN" --node "$NODE" \
  --scratch "$SCRATCH" --source difference.spx > "$SCRATCH/report.json"

python3 -I -B verify.py --compiler "$SPX" --lean "$LEAN" --node "$NODE" \
  --scratch "$SCRATCH" --source difference.spx --verify "$SCRATCH/report.json" \
  --emit-wasm > "$SCRATCH/verified.wasm"
```

Add `--artifact /absolute/path/app.wasm` to require equality with an
existing file. The verifier always builds from the source. It never
loads a supplied binary as the runtime candidate. It invokes the
existing [source, graph and runtime replay](../README.md#admission-and-evidence)
in a temporary directory, including Node execution of the rebuilt
program. It checks both the earlier certificate and the new writer
proof in the same Lean invocation. Receipt equality binds the program,
artifact, tool fingerprints, observations, proof input and audited
axioms. The fresh route does not require the benchmark compiler digest.

The checked output is either JSON or Wasm. A refusal writes no output
to stdout. Shell redirection can still create an empty file, so use a
fresh destination and check the exit code before publishing anything.
The Wasm file requires the declared SEMAPRAX host imports.

The existing [admission bounds](../README.md#admission-and-evidence)
apply. The default requires a checked decreasing rank on all syntactic
calls and an entry rank below 256.

## Finite recursive executions

Use `--finite` for cyclic tables. It requires a completed Lean source
derivation, numeric writer bounds and a completed file run that did
not hit the depth limit. The [recursive theorem](../total/Recursive.lean)
then identifies the observation for all sufficiently large fuels and
incoming depths. Every existing source, file, graph and runtime check
still runs. This mode produces a separate
`semaprax.kernel-stack.finite-file.v1` receipt. Receipts cannot be
exchanged between modes, even for an acyclic program.

```sh
python3 -I -B verify.py --compiler "$SPX" --lean "$LEAN" --node "$NODE" \
  --scratch "$SCRATCH" --source recursive/mutual.spx --finite \
  --verify recursive/mutual.json
```

Omit `--verify` to produce fresh evidence with different tools.
The [recursive comparison](../../../docs/COMPARISON-TWENTY-THIRD-FOLLOW-UP.md)
records the positive cases, refusal and proof boundaries.

## How the proof reaches bytes

1. [Integer encodings](Immediate.lean) cover every u32, i32 and i64.
   The reader consumes exactly the encoded prefix. At signed boundaries
   the final group must distinguish 63 from 64 and −64 from −65.
   Separate bounds cover the number of groups and every emitted byte.
2. [Framing](Framing.lean) distinguishes byte lengths from item counts.
   Each reader leaves the bytes of the next field untouched. The proof
   of a counted list only requires the element law on elements emitted.
3. [Opcodes](Opcode.lean) and [instruction lists](Stream.lean) cover
   typed constants, locals, calls, globals, simple operations and nested
   branches. Misplaced delimiters and void branches with an else arm
   are refused. Structural writer fuel and byte-based decoder fuel are
   independent. [Bodies](Section.lean) carry local groups and a final
   end marker. [Section 10](Closed.lean) counts and frames each body.
4. [Headers](Headers.lean) encode signatures, imports, indices and the
   entry export. [Function reconstruction](Functions.lean) checks the
   reset wrapper, result slot and typed operand stack against the
   original operations. It uses the same profile rules as the decoder.
   [Envelope reconstruction](Envelope.lean) checks all six sections
   and their order. [Serialization](Serialize.lean) deduplicates
   signatures in first-use order and enforces the one MiB module limit.
5. [Compilation](Whole.lean) uses the [source checker](../core/Admission.lean)
   and [lowering](../core/Build.lean). The file theorem derives decoder
   equality internally, then applies the [ranked execution theorem](../core/Total.lean).

## Rust integer writers and byte frames (#3149, #3152)

[The focused proof](RustI32.lean) starts with any 32-bit pattern and any
prior output. It models the cast to eight bits, low seven-bit mask, signed
shift, sign test and continuation bit of [`write_i32`](../../../src/wasm.rs).
Each successful push appends one byte. Within five pushes the loop stops
and leaves the prefix intact. The new bytes equal the signed recurrence
and [the independent reader](../core/Decode.lean) recovers the original
bits without consuming any part of an arbitrary suffix.

[The driver](rust_i32.py) checks the source of the helper and the entire
[string arm](../../../src/wasm/scalar_emit.rs) in both of its modes. Run
from this directory with Lean 4.34.0 and an empty scratch directory.

```sh
python3 -IB rust_i32.py
python3 -IB rust_frames.py
python3 -IB rust_i32.py --lean > "$scratch/Writer.lean"
(cd "$scratch" && lean -j1 Writer.lean)
```

The i32 command compiles the exact helper and operand lines with a
`Vec` sink and a stand-in string length. The [frame driver](rust_frames.py)
compiles the signed i64 and unsigned u32 loops, section, name and byte
writers with their actual `Vec<u8>` implementation. Both drivers reject
drift in the snippets before compiling them. The `--lean` command checks
both bindings, then joins the private reference encoders, independent
readers, [integer lemmas](Immediate.lean), [framing lemmas](Framing.lean)
and loop models in one unit.

[Signed i64](RustI64.lean) uses the [same loop](RustSigned.lean) as i32
with ten pushes available. [Unsigned u32](RustFrames.lean) needs at most
five. For a payload shorter than 2³² bytes, the length cast is exact.
The vector and section readers then recover the entire body while
leaving the suffix untouched. The name theorem assumes agreement on
the UTF-8 bytes, including embedded NUL. The section theorem checks
the tag and byte framing. It assumes both Rust dereferences yield the
same slice for the length and the append. It imposes no validity or
ordering rule on the contents.

Review the printed dependencies of the three `write_read` theorems and
`bytes_read`, `name_read` and `section_read`. The models assume the
BitVec operations describe the reviewed Rust and the sink appends
successfully. They do not derive Rust semantics, check allocation
failure or admit more programs to the receipt checker.

## Weighted scalar call frames (#3192)

A large function can consume several of the 256 available call units.
With two units per activation, the 128th activation fits exactly. The
next attempt reaches 258 and must fail before the function body runs.

[WeightedDepth.lean](WeightedDepth.lean) connects the bytes to the
independent instruction reader for all weights from 1 to 256. Given
a live counter at most 256, the attempted depth fits in i32. The guard
admits exactly the attempts through 256. On refusal the machine reports
the attempted depth and appends one call to import 6 with argument 18.
A normal return subtracts the same weight. A reset followed by admission
starts at that weight regardless of the previous counter. The separate
wraparound example shows why the live counter bound matters.

Run from this directory with a writable absolute scratch directory,
Rust and Lean 4.34.0. The [driver](weighted_depth.py) extracts the
[production helpers](../../../src/wasm/scalar_call_admission.rs) and
the Rust byte writers with a vector sink. It checks the existing
prefix, a reset and all 256 pairs of admission and decrement fragments.
The generated Lean file includes the bytes of each captured fragment.
The kernel compares them to the expressions used in the decoding proof.

```sh
python3 -IB weighted_depth.py --scratch "$scratch" --lean > "$scratch/DepthCheck.lean"
(cd "$scratch" && lean -j1 DepthCheck.lean)
```

The instruction reader consumes a fragment followed by an else or end
delimiter and leaves the remaining bytes intact. The proof assumes
global zero, the scalar seven-import model, a throwing failure import
and successful writes. Extraction, Rust execution, placement inside
the complete module and the HIR estimate of frame size remain outside
the proof. The receipt checker still excludes large frames.

Lean checked all 513 fragments. The Python harness rejected a changed
source file and nine individual byte mutations, including a change at
the signed immediate width transition at 64. The SHA-256 of the
concatenated fragments was
`4000bb8daa77c7e9e2422055af173a648e58ca557f71a1626e0e3d33eeb5471a`.

The [Web witness](weighted_web.py) builds a non-tail recursive export.
It follows the single export to its wrapper, checks the reset and target,
and reads the worker's prologue and normal exit. Run with absolute paths.

```sh
python3 -IB weighted_web.py --compiler "$SPX" --scratch "$scratch" --node "$NODE"
```

With compiler `b5a6b7a69` and Node 24.15.0, wrapper 9 called worker 7.
The worker charged two units. In one instance the arguments 127, 128,
127 produced 127, runtime code 1 (depth exceeded), then 127 again.
The base case consumes its own frame. The batch exit status was 1 as
expected. The actual module had SHA-256
`7716d915dc40718edd59e401cf4b1f759f4de5201a598f5d5c13ee49b265900c`.
This witness observes the public failure and recovery. The attempted
counter value comes from the model.

## Scalar string literals in memory (#3153)

This check follows the scalar path with a literal table starting at 1024,
without text exports or owned adapters. Given the strings visited by the
compiler, [the table model](RustTable.lean) appends each new byte string
once. Every earlier offset stays valid. A duplicate leaves both the table
and bytes unchanged. The exclusive end must fit a u32 before a new entry
is recorded. An empty string may share an address with the next entry.

[The data reader](RustData.lean) checks section 11, one active segment in
memory zero, the signed constant 1024, the end opcode, the payload length
and exhaustion inside the section. [The joint theorem](RustLiterals.lean)
connects each occurrence in a successful history to its decoded pointer
and byte count. Slicing the decoded segment at that location recovers the
original bytes. Neither reader consumes the suffix. The page calculation
gives the least whole number of pages that fits the table, up to 65,536.

With the same tool versions and scratch setup, run the commands below
separately. The first builds just the pinned Rust fragments. The second
includes the writer and frame proofs in the same Lean unit.

```sh
python3 -IB rust_table.py
python3 -IB rust_table.py --lean > "$scratch/Literals.lean"
(cd "$scratch" && lean -j1 Literals.lean)
```

[The driver](rust_table.py) checks concrete memory and data sections,
both operands and the call to import 7. Its eight histories include NUL,
multibyte UTF-8, duplicate and empty strings, 8,192 as both offset and
length, and the transition from one page to two. The exclusive-end
controls exercise the arithmetic without allocating the maximum table.

The proof assumes the visit order, exact UTF-8 input bytes, structural
map equality, a host with at least 32-bit sizes and successful allocation
and writes. The driver uses a Vec sink and minimal expression, layout and
diagnostic stand-ins. It does not derive the traversal from source, verify
host behavior or memory initialization by an engine, cover the distinct
borrowed-text profile, or change receipt admission.

## From a quoted token to literal bytes (#3155)

[The escape reader](RustEscapes.lean) consumes the text after a backslash.
It accepts the six simple escapes and one to six hexadecimal digits in a
braced Unicode escape when the value is a scalar. [The token reader](RustToken.lean)
starts on the opening quote. For every valid spelling the theorem recovers
the decoded UTF-8 bytes and leaves every character after the closing quote
untouched. Given a successful scalar table history containing those bytes,
the literal theorem recovers them from the decoded data segment using the
two decoded operands. There is no normalization or terminator.

```sh
python3 -IB rust_token.py
python3 -IB rust_token.py --lean > "$scratch/Token.lean"
(cd "$scratch" && lean -j1 Token.lean)
```

[The Rust controls](rust_token.py) compile pinned lexer code and exercise
the value forwarding expressions with stand-ins for the surrounding types.
They compare bytes, the unconsumed suffix, error code and spans on valid
and malformed inputs, including raw newlines, embedded NUL, truncated
escapes, combining marks, surrogate boundaries and a value above U+10FFFF.
The theorem assumes valid UTF-8, ordinary radix and scalar conversions and
the table assumptions above. It covers one token. Which tokens a module
visits, rewrites, parsing and resolution remain outside the proof. Malformed
input diagnostics are tested in Rust.

## The call following the literal operands (#3159)

The base scalar string path has ten function imports. The first seven
are arithmetic and contract imports. [The linkage proof](RustLinks.lean)
decodes and exhausts the type and import payloads, requiring module
`env` and function kind. Any supported tail of user signatures can follow
the five base signatures without changing these resolutions.

| Function index | Imported field | Type index | Signature |
| ---: | --- | ---: | --- |
| 7 | `spx_string_new` | 3 | (i32, i32) → i64 |
| 8 | `spx_string_eq` | 4 | (i64, i64) → i32 |
| 9 | `spx_string_clone` | 1 | (i64) → i64 |

[The call proof](RustCall.lean) reads both constants, opcode 0x10 and
the unsigned function index, then resolves the decoded index. For every
occurrence in a successful history, the call targets the constructor,
the arguments select the original bytes and the code and data readers
leave arbitrary suffixes intact. Changing just the index to 8 in the
control selects equality.

```sh
python3 -IB rust_links.py
python3 -IB rust_links.py --lean > "$scratch/Links.lean"
(cd "$scratch" && lean -j1 Links.lean)
```

[The Rust driver](rust_links.py) exercises the pinned interner and
selected emission code. It checks four signature histories, including
type reuse and multi-byte indices. Nine corruptions cover the target,
names, module, kind, signatures, count and truncation. Four source
changes must also be refused. Lean assumes the interning order for
the base prefix. These checks take the user signatures as lowered
lanes and assume successful writes. They exclude print, owned and
extension groups, exports, host execution and engine validation.

## Two literal comparisons in raw Wasm (#3163)

[The comparison theorem](StringComparison.lean) connects two valid
quoted tokens, the first-seen table for their bytes, two consecutive
constructor calls and the equality call. It handles the optional
`i32.eqz` and the i64 branch returning 1 or 0. Under a byte-copy model
with two distinct fresh handles, the result is 1 exactly when the selected
source comparison holds. Empty and duplicate values can share offsets.

[The independent checker](string_compare.py) accepts a narrower enclosing
program. It expects two lines, each terminated by LF, with exactly the
spacing below. Replace either quoted token with any admitted spelling
and choose `==` or `!=`. Input is limited to 256 KiB of UTF-8.

```text
module string.compare;
@id("app.main") fn main() -> i64 { if "abc" == "def" { 1 } else { 0 } }
```

[The capture program](string_emit.rs) calls the Rust library's ordinary
check and `wasm::emit_module`. The default CLI Web package can select a
different representation. Before any engine call, `validate(source, raw)`
independently decodes the two tokens and checks the [entire file](string_envelope.py),
including all import types, worker, depth guard, depth cleanup, reset
wrapper, exports, memory size, code and exact data order. A byte change
that merely swaps the two different operands fails even when the answer
would be the same. Equivalent spellings that decode to identical bytes
can produce identical modules.

The [Node probe](string_trace.mjs) receives only prevalidated modules.
Each case gets a fresh instance. It calls the same export twice with
fresh handle stores, checking both traces and results. The probe copies
each byte slice before recording it. It never decodes the copy as text,
so a leading U+FEFF is preserved.

Run from this directory. Use a matching rustc, `rlib` from the exact
checkout and `deps` from the same private Cargo output. The scratch
directory must be writable and separate from the source.

```sh
python3 -IB rust_links.py --lean > "$scratch/Comparison.lean"
printf '\n' >> "$scratch/Comparison.lean"
cat StringComparison.lean >> "$scratch/Comparison.lean"
(cd "$scratch" && lean -j1 Comparison.lean)
rustc --edition 2021 -L "dependency=$deps" --extern "semaprax=$rlib" \
  string_emit.rs -o "$scratch/emit"
python3 -IB string_compare.py --emit "$scratch/emit" --node "$(command -v node)"
```

Lean 4.34.0 checked `linked_comparison` at `360622c8b`. The printed
dependencies were `propext`, `Classical.choice` and `Quot.sound`.
Against the raw library built at `e998ea3ae`, 12 modules passed both
calls under Node v24.15.0. They include leading U+FEFF, NUL, empty and
duplicate strings, composed and combining forms, signed immediate widths
and the transition from one page to two. The checker refused 15 damaged
modules, five mismatched or malformed sources and five invalid escapes.

The theorem uses the token, history and import assumptions above and
models the two operations on immutable byte copies. The independent
checks exercise production emission and one local engine. The checker
itself, surrounding parser and wrapper execution, physical allocation,
host lifetime, reentrancy, other runtimes and other source shapes remain
outside the theorem. No new receipt format or deployment authority follows.

## Default Web string equality (#3167)

The default CLI package compares two owned strings by byte length first.
If lengths agree, the [caller](../../../src/wasm/aggregate/string_runtime.rs)
uses `starts_with` and inverts the answer for `!=`. When both addresses
resolve in the module, [the helper](../../../src/wasm/aggregate/text_memory.txt)
calls `same_bytes`. It accepts identical addresses immediately, compares
eight bytes per unaligned little-endian load, then checks the remaining
bytes one at a time.

[WebEquality.lean](WebEquality.lean) models immutable memory. `load64_eq`
connects word equality to equality of eight-byte slices. `same_correct`
covers arbitrary lengths, including zero, and allows overlapping ranges.
`prefix_correct` and `comparison_correct` connect the resolved prefix path,
length gate and optional negation to byte equality or inequality.
`load_bounds` separately bounds a one- or eight-byte step that fits in a
live memory32 span. The model assumes correct unsigned lengths, address
resolution and live ranges. It does not derive allocation, cleanup,
JavaScript fallback semantics or engine execution.

From this directory, set `SPX` to the matching compiler and `scratch` to
a fresh writable directory. Use Lean 4.34.0 and Node.

```sh
lean -j1 WebEquality.lean
cat > "$scratch/eq.spx" <<'SPX'
module string.compare;
@id("app.main") fn main() -> i64 { if "abc" == "def" { 1 } else { 0 } }
SPX
cat > "$scratch/neq.spx" <<'SPX'
module string.compare;
@id("app.main") fn main() -> i64 { if "abc" != "def" { 1 } else { 0 } }
SPX
"$SPX" build "$scratch/eq.spx" --target wasm -o "$scratch/eq"
"$SPX" build "$scratch/neq.spx" --target wasm -o "$scratch/neq"
node web_equality.mjs "$scratch/eq/app.wasm" "$scratch/neq/app.wasm"
```

[The driver](web_equality.mjs) pins the type, import, function and export
sections and the bodies of worker 18, wrapper 19, address resolver 21,
`same_bytes` 44 and `starts_with` 45. Function 46 (`contains`) is outside
this proof and its body is unpinned. The driver extracts both comparison
gates and runs them with helpers 44 and 45 in a synthetic module. It
supplies memory, an address resolver and a counted fallback. Controls
cover chunk boundaries, unequal lengths, unaligned reads, overlap, memory
ends and mutations of the stride, tail comparison and length gate.
The original modules are never instantiated by this driver. These checks
do not certify a complete package or change receipt admission.

Lean 4.34.0 checked all five results at `7e6ea5511`, with dependencies
limited to `propext`, `Classical.choice` and `Quot.sound`. On captures
from `a76f3b88d`, Node v24.15.0 passed 104 comparisons, fallback dispatch,
bounds and three mutation controls. For a ninth byte past the memory end,
the helper returns false on an unequal initial word and traps on an equal
initial word. Only the latter reaches the invalid byte.

## Shared output budget and Wasm publication (#3156)

The writer proofs above assume every append succeeds. [RustBudget.lean](RustBudget.lean)
models pushes, slice appends and copies between buffers that share one
initially clear budget. With a zero reservation floor, `exact_debit` proves
that when the entire sequence fits, every buffer agrees with uncapped
execution and the remaining budget equals the initial limit minus all
appended bytes. Copies pay for the source bytes again. If the sequence
exceeds the limit, overflow stays set even when a later write fits.
The `publication` theorem shows that the [overflow check](../../../src/target_evidence.rs)
in `bounded_wasm_with_limit` returns the complete selected buffer exactly
when the sequence fits, assuming the other checks succeed.

Run from this directory with `rustc`, Lean 4.34.0 and an empty scratch
directory. Both modes check the source pins before proceeding.

```sh
python3 -IB rust_budget.py
python3 -IB rust_budget.py --lean > "$scratch/Budget.lean"
(cd "$scratch" && lean -j1 Budget.lean)
```

At `d23e0da91`, the [Rust driver](rust_budget.py) passed the controls,
including nine source drift refusals, and Lean 4.34.0 checked the eight
theorems whose dependencies the unit prints. A two-byte temporary and
its four-byte section cost six bytes. Limits of five and four both
refuse publication. With one byte left, skipping `[1, 2]` then appending
`7` leaves `[7]` in the buffer, which the overflow check rejects.
The zero-floor assumption matters. With a floor of one and a limit of
four, the header `[11, 2]` survives a skipped two-byte payload without
setting overflow.

The model takes the operation sequence as input and assumes distinct
buffer identities, stable byte slices, successful allocation and no
nested budgets or unrelated charges. The driver uses the pinned
[`CappedVec`](../../../src/bounded_output.rs), writer and overflow check
with stand-ins for the program, diagnostics and validated emitter. This
does not establish the compiler's traversal, Wasm validity, process
memory use or the behavior of callers that omit the check.

## Reproduce the pinned comparison

```sh
python3 -I -B codec_replay.py --compiler "$SPX" --lean "$LEAN" \
  --scratch "$SCRATCH" --verify receipt.json
SPX="$SPX" SCRATCH="$SCRATCH" python3 -I -B test_codec.py -v
SPX="$SPX" NODE="$NODE" LEAN="$LEAN" SCRATCH="$SCRATCH" python3 -I -B test_verify.py -v
```

The [corpus receipt](receipt.json) binds the original [version 4
trial](../receipt.json), its compiler, proof files and 21 rebuilt
modules. The replay checks every complete file and code section.
It retains a separate proof for the 20 ranked entries. The recursive
`countdown` still requires its concrete evaluation. Node observations
are recorded in the earlier trial. The pinned writer comparison does
not rerun Node.

This is a proof about a Lean compiler for a scalar profile, plus
translation validation of particular production files. The proof
does not establish general refinement of Rust source parsing, graph
projection or code generation. Host arithmetic and Wasm execution
remain models. See [the production scope](https://github.com/wavect/semaprax/issues/2528)
for remaining obligations.
