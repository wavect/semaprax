# Compare named tests across local backends

`portable.py` discovers persistent, pure, zero-argument `test_` functions returning `i64` in a checked standalone module. It runs selected roots through the interpreter, native executable and Core Wasm using the concrete backend audit. Supply trusted programs and trusted absolute paths to the compiler, Clang, Node and a private scratch directory.

```sh
python3 -I -B scripts/verification_audit/portable.py --compiler "$SPX" --source "$SOURCE" --scratch "$SCRATCH" --clang "$CLANG" --node "$NODE" --list
python3 -I -B scripts/verification_audit/portable.py --compiler "$SPX" --source "$SOURCE" --scratch "$SCRATCH" --clang "$CLANG" --node "$NODE" --case example.test --strict > "$REPORT"
python3 -I -B scripts/verification_audit/portable.py --compiler "$SPX" --source "$SOURCE" --scratch "$SCRATCH" --clang "$CLANG" --node "$NODE" --case example.test --strict --brief --verify "$REPORT"
```

Supply a module without a `main`. The driver appends a private,
compiler-checked `app.main` for discovery, then a fresh wrapper for
each selected test. The wrapper returns the root's value. Its reflexive
postcondition leaves result checking to the original contracts and the
zero-return rule. Each wrapper's digest, graph and revision appear
alongside the observations. Input files are never rewritten.

Listing executes no case. Up to 16 eligible roots are accepted. Omit
`--case` to run the entire discovered set or repeat it with exact
stable identities. An empty inventory is valid for listing only. Duplicate
and unknown selectors are refused before dispatch. Direct calls from a
selected test can still execute other functions.

A case passes only when all three lanes return zero. Contract failures,
nonzero returns and disagreements are failures. Missing targets, refused
builds and unavailable observations make a case incomplete. Inspect the
target counts for a known failure on another lane of an incomplete case.
The full record retains each observed value or failure phase. Use
`--summary` for counts in pass/fail/incomplete order, or `--brief` for
the failure rows and a digest of the complete result. `--verify` accepts
an absolute path and compares freshly evaluated full bytes, including LF.
It never uses an earlier record to select a case, tool or artifact.

Exit 0 means successful listing or all selected cases passing. Exit 1
signals an observed failure or disagreement. An incomplete run without
an observed failure returns 3, or 1 under `--strict`. Refusal returns 2.
This is finite local evidence, with the same trusted-tool and environment
limitations as [the backend audit](BACKENDS.md).
