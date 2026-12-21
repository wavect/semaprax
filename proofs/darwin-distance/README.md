# Checked absolute difference on Darwin arm64

[AiLang's subAbs](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/math.aos#L43-L56)
subtracts before taking the absolute value. [SEMAPRAX's fixture](distance.spx)
does that in signed 64-bit arithmetic. Subtraction and negation can fail
independently. When the exact difference is −2⁶³, subtraction succeeds but
negation fails. Computing the magnitude first and checking its range once
would lose the failure site.

## Local result

The [receipt](local.json) records 49 interpreter and native observations,
the source and checked graph identities, generated C, object and linked
image digests, Lean results and instruction offsets for five symbolic paths.
Each operand ranges over the seven-element set containing the signed
minimum, minimum plus one, −1, 0, 1, maximum minus one and maximum.
At initial depth zero we observed 33 values, 13 subtraction failures and
three negation failures. The harness requires an untouched sentinel on
failure and a restored call depth.

| Initial condition, evaluated in order | Result |
| --- | --- |
| Unsigned call depth at least 256 | Runtime failure 1 |
| Exact difference below −2⁶³ or above 2⁶³ − 1 | Arithmetic failure 2 |
| Exact difference equal to −2⁶³ | Arithmetic failure 8 |
| Remaining negative difference | Publish its negation |
| Nonnegative difference in range | Publish it directly |

## How the evidence fits together

1. [emit.rs](emit.rs) parses the canonical file, verifies it, resolves the
   HIR, checks formatting, records the graph and calls the compiler's
   ordinary `codegen::emit_c`. It also checks each interpreter envelope
   against the exact source. The [driver](validate.py) pins the graph and
   the stable ID `lib.distance` and checks each result against Python
   integer arithmetic.
2. [driver.c](driver.c) gives the generated process entry a different
   name while including the emitted C. Its private, externally visible
   `distance_call` forwards the context, two signed inputs and output
   pointer to the generated declaration selected by hexadecimal stable ID.
   Clang inlines the declaration into that wrapper at O2. Keeping the
   wrapper uninlined preserves arbitrary ABI inputs. The command-line
   harness accepts only driver-supplied canonical decimal arguments in
   this experiment. This is a private test executable using production
   lowering. It has no native callable v2 admission or loader authority.
3. [Distance.lean](Distance.lean) proves precedence, the exact success
   relation and sufficiency of a signed 65-bit difference for all pairs
   of signed inputs. The verifier checks the theorem file and axiom lists.
4. [linked.py](linked.py) admits one reviewed thin Mach-O layout. It
   checks the load-command and symbol table digests, resolves the
   `_distance_call`, `_main` and status push symbols and validates the
   imported zero-fill stub. The checked interval starts at unslid address
   `0x1000004e0` and ends before `0x100000704`. A different valid compiler
   layout may be refused. The existing [A64 state model](../darwin-countdown/state.py)
   supplies the register, flag and stack semantics for the common subset.
   The new executor models the actual SUBS, B.VC and NEG words in the
   548-byte entry. It computes the signed overflow flag from signs and
   compares path outcomes against a separately widened 65-bit subtraction.
5. Z3 checks that the five input classes partition all signed operand
   pairs and unsigned 32-bit initial depths. Each class must be satisfiable.
   Symbolic execution follows each reachable branch through RET, checks
   arguments to runtime calls, status domain, code, class, retryability,
   arithmetic detail writes, restored depth, stack and callee-saved
   registers. Only the two success paths may write the output. The
   validator finally compares the full entry digest.

The checked model assumes correct instruction semantics and extraction,
a conforming loader and ABI, valid aligned disjoint live memory without
address wrap, sufficient stack, and a working status arena. On failure,
push is assumed to return true, set a nonzero token for the newest fresh
record, and preserve the modeled context fields. The imported zero-fill
operation is assumed to honor its arguments. The symbolic checks start
at the wrapper, leaving argument parsing, startup and I/O outside the
theorem. The correspondence between Lean, graph and instruction model
is manually reviewed. Neither the decoder nor the compiler is formally
verified by these checks.

## Reproduce

Use the repository root, an existing private absolute `SCRATCH` directory,
a private `CARGO_TARGET_DIR` under this checkout's `target`, and the
absolute path `LIB` of the matching development
`debug/deps/libsemaprax-*.rlib`. Choose trusted absolute paths to Python
3.13 with z3-solver 5.5.0.0 (`PY`) and Lean 4.34.0 (`LEAN`). The recorded
execution used Apple Clang on Darwin arm64. Run each step separately.

```sh
export TMPDIR="$SCRATCH" LEAN
export HELPER="$SCRATCH/emit"
p=proofs/darwin-distance
rustc --edition=2021 --extern semaprax="$LIB" \
  -L dependency="$CARGO_TARGET_DIR/debug/deps" "$p/emit.rs" -o "$HELPER"
set -- --helper "$HELPER" --clang /usr/bin/clang --lean "$LEAN" --scratch "$SCRATCH"
"$PY" -B -I "$p/validate.py" "$@" > "$SCRATCH/first.json"
"$PY" -B -I "$p/validate.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/again.json"
cmp "$SCRATCH/first.json" "$SCRATCH/again.json"
"$PY" -B -I "$p/test_distance.py" -v
```

Replay rebuilds all observations using only the tools selected at invocation.
Stale evidence causes exit 2 without a partial receipt. Changing the
toolchain, driver or helper can invalidate the saved bytes. The local
tests also require the reviewed layout. They mutate individual instruction
bits and status constants in memory only, without executing modified code.
