# Create a standalone module from a short draft

Use this private host tool once when creating a module. It converts a short
ASCII draft to conventional checked SEMAPRAX source. Keep the emitted
`.spx` as the editable source of truth. Existing declarations must retain
their persistent IDs across renames and revisions. Never regenerate their
IDs from names.

From the repository root, with an absolute trusted compiler path in
`SPX` and an absolute private scratch directory in `SCRATCH`, run

```sh
python3 -I -B scripts/graph_review/new_module.py --compiler "$SPX" --scratch "$SCRATCH" <<'DRAFT'
probe app
fn clip(x:i64,limit:i64)->i64{if x>limit{limit}else{x}}
fn main()->i64{clip(27,21)}
DRAFT
```

This emits exactly the bytes of [clip.spx](../../benchmarks/cross-language-v1/thera/cases/clip.spx).
The new module is `probe` and its function IDs are `app.clip` and
`app.main`. Supply `--input FILE` to read a draft from a regular file.
Inspect stdout before saving it to a new path. Shell redirection can
truncate an existing file even on refusal. The program itself only writes
disposable compiler inputs in scratch and canonical source to stdout.

## Draft rules

- The first line contains the module name, one ASCII space, an ID prefix
  and LF. Each name or prefix has one to four dot-separated components.
  Each component matches `[A-Za-z_][A-Za-z_0-9]{0,62}`. The `core` identity
  namespace is reserved. The compiler further checks its own naming rules.
- Follow with 1 to 64 ordinary function declarations. Start each `fn`
  at column zero, with spaces before the function name and an opening
  parameter list on the same line. Function names use one component.
  Bodies can span lines. The final LF is optional. Only printable ASCII
  and LF are accepted, with at most 64 nested delimiter pairs.
- Omit all annotations, module declarations, permissions, imports, types
  and other top-level declarations. Comments and quoted literals are
  excluded to make declaration boundaries unambiguous. Generic functions
  and duplicate names are refused.
- The draft is limited to 64 KiB, canonical source to 1 MiB and the
  checked graph to 16 MiB. Each compiler invocation has a 60-second
  timeout. Use ordinary SEMAPRAX source outside this subset.

The helper inserts one explicit ID per function by joining the prefix,
a dot and the name. The chosen namespace must be fresh. This standalone
tool cannot check other modules for collisions. It formats a disposable
copy, verifies canonical formatting, runs the normal compiler check and
regenerates a module graph from the exact returned bytes. The graph must
be v10 or v15 with no permits, the expected module, entry point and
explicit persistent functions, plus the known compiler-owned Option and
Result declarations. Compiler drift and unexpected identities refuse.
No candidate program runs. A trusted compiler and stable files are assumed.

Exit 0 emits canonical source. Exit 1 reports a refusal on stderr without
partial source, and exit 2 denotes invalid command syntax. The Python API
is `create(compiler: Path, scratch: Path, raw: bytes) -> bytes`.
The draft format changes neither the parser nor the canonical language.
Count the complete draft including its first line when measuring authoring
tokens. Count the resulting canonical file separately.

Run focused tests including the compiler round trip with

```sh
SPX="$SPX" TMPDIR="$SCRATCH" python3 -I -B -m unittest discover -s scripts/graph_review -p test_new_module.py -v
```
