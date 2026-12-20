# Concrete backend comparison v1

Use `backends.py` for a trusted standalone source with a persistent
`app.main` named `main`, no parameters, a signed 64-bit result and at least
one postcondition. It admits the complete audited scalar graph profile and
a pure persistent call tree. It runs the checked interpreter, builds the
ordinary native executable and the Core Wasm package, and invokes each
target once. Only explicitly selected trusted programs should be executed.
This is a local execution tool with the operator's permissions.

```sh
python3 -I -B scripts/verification_audit/backends.py \
  --compiler "$SPX" --source "$SOURCE" --scratch "$SSD_SCRATCH" \
  --clang "$CLANG" --node "$NODE" --strict
```

Supply absolute paths and an existing scratch directory. The private
directory holds an exact snapshot and the build outputs. The native driver
finds the supplied Clang via a private search path. The Wasm runner checks
the module's import list before instantiation. The report binds source,
graph, selected binaries, runner and observed executable artifacts to SHA-256
digests. Tool and source bytes are reread, and artifacts are checked before
and after execution. Keep the filesystem stable and trusted. These checks
cannot detect substitution followed by restoration. Compiler drivers can
invoke a system toolchain. The report does not identify every transitive
library, SDK, interpreter or linker, and binary digests can vary by build.

`semaprax.concrete-backends.v1` compares exact canonical signed return
values or the failing contract phase. It does not assert a matching failing
frame, trace, full-program equivalence or a proof. Missing tools, refused
builds, malformed results, timeouts, other failures and unsupported graphs
remain incomplete. Standard output contains one JSON report after a valid
audit. Input or binding refusal exits 2. Disagreement always exits 1.
`--strict` also exits 1 for an incomplete run or an agreed contract
failure. Only `agreed_return` passes strict mode. Without strict mode, a
report can describe incomplete execution or an agreed failure with exit 0.

The focused `test_backends.py` suite runs the three real backends when
`SPX`, `CLANG` and `NODE` are all supplied. Use an SSD `TMPDIR`.
