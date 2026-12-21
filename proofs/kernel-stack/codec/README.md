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

## Reproduce the pinned comparison

```sh
python3 -I -B codec_replay.py --compiler "$SPX" --lean "$LEAN" \
  --scratch "$SCRATCH" --verify receipt.json
SPX="$SPX" SCRATCH="$SCRATCH" python3 -I -B test_codec.py -v
SPX="$SPX" NODE="$NODE" LEAN="$LEAN" SCRATCH="$SCRATCH" python3 -I -B test_verify.py -v
```

The [corpus receipt](receipt.json) binds the original [version 4
trial](../receipt.json), its compiler, proof files and 18 rebuilt
modules. The replay checks every complete file and code section.
It retains a separate proof for the 17 ranked entries. The recursive
`countdown` still requires its concrete evaluation. Node observations
are recorded in the earlier trial. The pinned writer comparison does
not rerun Node.

This is a proof about a Lean compiler for a scalar profile, plus
translation validation of particular production files. The proof
does not establish general refinement of Rust source parsing, graph
projection or code generation. Host arithmetic and Wasm execution
remain models. See [the production scope](https://github.com/wavect/semaprax/issues/2528)
for remaining obligations.
