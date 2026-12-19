# A small compiler written in SEMAPRAX

[compiler.spx](compiler.spx) translates one postfix expression into a pure
SEMAPRAX module. Each instruction produces one named temporary. The translator
reads a file and writes source. It never evaluates or runs the supplied text.

## Run the checked example

From the repository root, set `SPX` to the absolute path of a trusted
SEMAPRAX executable. The hosted check uses Linux x86-64 release v0.10.1,
Python 3 and a native Clang toolchain.

```sh
bash proofs/postfix/walkthrough.sh "$SPX"
```

The [script](walkthrough.sh) copies the four fixtures into a temporary directory.
It checks the compiler and its formatting, builds the native translator and
compares its output byte for byte with [sample.spx](sample.spx). It then
checks the generated module and its formatting, validates the translation
independently, and verifies that unpacking a compact response reproduces the
full trace. Only then does it run the checked example in the interpreter.

[The sample](sample.post) adds 1 and 2, multiplies by 7 and negates the
product. The focused trace shows the first three instructions. Row
`[2,4,"+",[0,1],3]` means instruction 2 at byte 4 adds the results of
instructions 0 and 1 to get 3. The final result is `-21`.
[The rejected input](rejected.post) tries to subtract with one operand.
The script requires exit 2, empty stdout and exactly `invalid expression`
followed by LF on stderr.

## Input and failure behavior

Pass one readable relative UTF-8 file. Each ASCII digit pushes its own value,
so `72-` means 7 minus 2. Operators `+`, `-` and `*` take two values,
and `~` negates one. Space, tab, CR and LF are ignored. The language permits
128 input bytes, 31 instructions and eight live stack entries at most. A
complete program must leave one value. Malformed expressions and wrong
argument counts use the refusal above. File and decoding failures belong to
the runtime. The size check occurs after reading the file. It does not bound
file I/O or protect against oversized reads. The example assumes working
output streams and does not check for a short write.

## Retrieve just the needed instructions

```sh
tools=benchmarks/cross-language-v1/repair_context
src=proofs/postfix/sample.post
out=proofs/postfix/sample.spx
python3 -B "$tools/postfix_trace.py" "$src" "$out" --at 2
(
  set -eu
  demo=$(mktemp -d)
  trap 'rm -rf -- "$demo"' EXIT
  python3 -B "$tools/postfix_recipe.py" --pack "$src" "$out" > "$demo/recipe.json"
  python3 -B "$tools/postfix_recipe.py" --unpack "$demo/recipe.json"
)
```

Omit `--at` for the full trace. Rows use zero-based instruction and byte
offsets. The compact recipe carries the exact expression, including whitespace,
and a digest over both length-prefixed inputs with a schema prefix. A local
reader renders the module and validates it before returning the trace. Supply
`--expect` with a previously trusted binding to pin either trace retrieval or
unpacking to a particular pair. An untrusted sender can replace both data and
digest. The digest confers no authority.

## Check the mathematical model

With Lean 4.34.0 already installed, use its absolute binary path in `LEAN`.
These commands need no package download.

```sh
(
  set -eu
  demo=$(mktemp -d)
  trap 'rm -rf -- "$demo"' EXIT
  cp proofs/postfix/{Model,Registers,Bindings}.lean "$demo/"
  cd "$demo"
  export LEAN_PATH=.
  for unit in Model Registers Bindings; do
    "$LEAN" -j1 -o "$unit.olean" "$unit.lean"
  done
)
```

[Model.lean](Model.lean) proves tree and stack agreement, with every
intermediate in the signed i64 range for the bounded tree.
[Registers.lean](Registers.lean) proves the arithmetic used to encode temporary
identifiers. [Bindings.lean](Bindings.lean) connects a stack of references and
a store to the stack of values, including missing operands. These theorems
do not establish that the parser, renderer or machine code implements the
model. The [focused workflow](../../.github/workflows/opt-postfix.yml)
checks the model and independently runs the examples. See the
[review](../../docs/RATTLE-EIGHTH-REVIEW.md) for the observation records,
exact coverage, measured costs and limits.
