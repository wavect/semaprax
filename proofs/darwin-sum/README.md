# Checked summation in a linked Darwin arm64 executable

[AiLang's recursive sum](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/examples/bench/loop_compute.aos)
adds the argument to the value returned by the next frame. That makes a
useful test of checked arithmetic, unlike a recursion that only returns zero.
[The SEMAPRAX fixture](sum.spx) keeps the stable ID `lib.down` from the
[countdown experiment](../darwin-countdown/README.md) and names the new
function `sum`. This is a separate, pinned program revision. It uses
ordinary `build --target native` with no code-generator changes.

The [local receipt](local.json) records an interpreter observation, linked
image digest, process status and both output streams for each input.
The CLI checks formatting and the verified graph before building. Its
independent reference uses `n * (n + 1) / 2` and a 256-frame ceiling.
The initial call already has `main` at depth one. Reaching zero requires
one more admission.

| Input | Observed result | Linked validation |
| --- | --- | --- |
| 0 | 0 | Execution only. Clang folded away the helper. |
| 1, 3, 64 | 1, 6, 2080 | Success and recursive return |
| 254 | 32385 | Last admitted input |
| 255, 300 | Call depth exceeded, native exit 73, empty stdout | Failure propagation |

## Evidence and assumptions

[Sum.lean](Sum.lean) proves by induction that for nonnegative `n` and
positive entry depth `d` the modeled function returns the triangular number
exactly when `n + d < 256`. Otherwise it selects depth failure. Every
successful result is at most 32385. Its recurrence checks signed overflow
when adding a nonnegative argument to a nonnegative child result. A depth
failure bypasses that addition. The driver requires the pinned theorem
bytes and checks all four axiom inventories.

[The symbolic executor](summation.py) uses the existing
[Mach-O reader](../darwin-countdown/macho.py) and
[A64 state model](../darwin-countdown/state.py). For each positive
fixture it extracts the linked helper, checks the expected layout and
follows the following paths through RET under explicit call contracts.

- At depth 256 the helper requests the depth status and returns the
  nonzero token without publishing a value. The capacity test precedes
  the zero test.
- Otherwise zero returns zero. A positive argument calls the same helper
  with `x - 1`, increased depth and a fresh output slot. A child failure
  propagates its token without adding or publishing. A successful child
  can return **any** word from 0 through 32385 in this check. The frame
  must publish the sum exactly once after restoring depth.
- The entry wrapper is checked separately for the selected literal. Its
  helper call uses the recurrence's result or depth status as a summary.
  The checker verifies the printed value or depth diagnostic and exit
  status, plus stack and preserved-register restoration.

At helper offsets `0xe4` and `0xe8` the image contains
`ADDS X8, X21, X8` and `B.VC` to `+0x1d0`. The decoder rejects a different
width, shift, register, condition or target. Z3 compares signed overflow
derived from the operand and result sign bits with the range of an exact
65-bit signed addition for **all pairs of 64-bit words**. The success value
must sign-extend to that exact sum. At overflow, the checker separately
follows the fallthrough at `+0xec` up to the call requesting
`semaprax.arithmetic.v1` code 1. This path is unreachable under the
bounded recurrence. The overflow check ends at the status call. It does
not establish downstream formatting or arena behavior on this path.

The correspondence between the pinned source, Lean recurrence and Z3
frame assumptions is reviewed manually. Lean does not certify the decoder
or machine interpreter. The checks assume trusted tools, correct extraction
and instruction semantics, normal loader and ABI behavior, live aligned
disjoint storage, no address wrap, adequate stack, a stable stack guard,
a functioning status arena and successful library calls and I/O. Negative
inputs are outside the source precondition. This is local translation
validation for this family of images. It confers no runtime authority and
does not prove the compiler, the entire backend or other architectures.

## Reproduce

From the repository root, set `PYTHON` to an absolute Python 3.13 path
with `z3-solver==5.5.0.0`, `LEAN` to Lean 4.34.0, `SPX` to the ordinary
SEMAPRAX CLI and `TMPDIR` to a private absolute scratch directory on the
build volume. Use a trusted Darwin arm64 host with Apple clang. Run each
command separately.

```sh
export SPX TMPDIR
proof=proofs/darwin-sum
validate_sum() {
  "$PYTHON" -I -B "$proof/validate.py" --compiler "$SPX" \
    --clang /usr/bin/clang --lean "$LEAN" --scratch "$TMPDIR" "$@"
}
validate_sum > "$TMPDIR/first.json"
validate_sum --verify "$TMPDIR/first.json" > "$TMPDIR/repeat.json"
cmp "$TMPDIR/first.json" "$TMPDIR/repeat.json"
"$PYTHON" -I -B "$proof/test_sum.py" -v
```

`--verify` recomputes all observations locally before exact comparison.
It never uses tool or input selections from an old receipt. Exit 2
indicates refusal. A valid but different compiler, linked layout, proof
tool or validator can invalidate an archived receipt. The tests rebuild
the 64 case and flip every bit of both arithmetic instructions, plus
selected status, call and publication bits. Modified code is inspected
only in memory and never executed.
