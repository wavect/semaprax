# Does a failing Wasm guard actually stop execution?

[Host.lean](Host.lean) extends the [private-entry status proof](MODULE.md#private-entry)
through the host call and its continuation. The host can throw or return.
The model assumes it cannot re-enter Wasm or write the depth global.

For a [canonical source and complete module](Source.lean), the only premise
of `SelectorHost.bound` is successful source and module admission.
`SelectorHost.decoded_of_translation` proves that [translation
validation](Translation.lean) alone implies both guard checks. Lean follows
the section and body reads from module extraction. For the caller it
reconstructs the exact bytes from the decoded entry instructions. For the
helper it uses the prologue pinned by the reference lowering.

The `guard_bytes` theorem proves that decoding a guard requires exactly
`04 40 41 12 10 06 00 0b` before the remaining instructions. A returning
import therefore resumes at `unreachable`. A throwing import leaves the
frame immediately.

For every initial unsigned i32 depth and either host response,
`SelectorHost.bound` proves the following trace.

| Initial depth | Events | Terminal state |
| --- | --- | --- |
| 0 through 254 or 4,294,967,295 | None | Graph value, original depth |
| 255 | Helper calls import 6 with 18 at depth 257 | Host exception or Wasm trap at 257 |
| 256 through 4,294,967,294 | Caller calls import 6 with 18 at depth d + 1 | Host exception or Wasm trap at d + 1 |

A failed extraction produces no trace. A guard event carries exactly one
call, no result and no depth restoration. The frame name is model data.
The host sees the argument and the test probe reads the depth global.
The public scalar export resets depth, so the probe temporarily exports
the private main and depth only in test copies.

## Why the trap instruction matters

The [replay](host_replay.py) changes the caller's or helper's
`unreachable` to `nop` in separate copies. Both edits leave valid Wasm
that the proof profile must refuse. Lean checks that neither edit produces
a modeled trace at any initial depth or host response. The caller edit
fails module extraction. The helper edit passes extraction but fails
instruction decoding. With a returning host and initial depth
256, the edited caller reaches the helper and issues a second callback at
258. At 4,294,967,294, the helper's increment wraps to zero and the same
edited caller returns a value after reporting failure. Editing only the
helper allows a value after the callback at initial depth 255.

## Focused replay

Use the absolute tool paths and private scratch directory from the
[selector replay](README.md). Python needs the existing Z3 package for the
shared graph code. This replay takes the graph directly from the CLI.
Run these commands separately.

```sh
D=proofs/wasm-select
set -- --compiler "$SPX" --lean "$LEAN" --node "$NODE" --scratch "$SCRATCH"
"$PY" -I -B "$D/test_host_replay.py"
"$PY" -I -B "$D/host_replay.py" "$@" > "$SCRATCH/host.json"
"$PY" -I -B "$D/host_replay.py" "$@" --verify "$SCRATCH/host.json"
```

The five fresh CLI builds must match the source, CLI graph, expression and
module digests in [module.json](module.json). Each Lean theorem embeds
literal source and file bytes. Node checks eleven starting depths and two
host responses for three copies of each program. The receipt binds all
330 calls, tool and input hashes, generated proof digest and ordered axiom
inventory. Receipt verification rebuilds before comparing bytes.
See the [recorded host receipt](host.json) for the exact tool identities.

The proof assumes the handwritten Wasm and host models, the literal
transfer into Lean, Lean and its reported axioms. The finite Node checks
also trust the instrumentation and engine. This covers the closed selector
profile. Arbitrary host effects, general compiler correctness and the
JavaScript runtime's public status normalization remain outside the proof.
