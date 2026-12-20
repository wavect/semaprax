# Create a checked module from stdin

Status: Editor guide.

Audience: editor and language server developers.

This additive [editor-buffer](CANONICAL-COMMENTS-V1.md) operation creates
a fresh standalone SEMAPRAX module. It needs no Python package, project,
existing file, or compiler service. The executable performs the checks
in memory and writes canonical source to stdout. Only use it when the
chosen identity prefix is new. For a short entry expression or several
independent programs, see [checked sketches](EDITOR-SKETCH-V1.md).

```sh
semaprax editor-buffer create 4096 <<'DRAFT'
probe app
fn clip(x:i64,limit:i64)->i64{if x>limit{limit}else{x}}
fn main()->i64{clip(27,21)}
DRAFT
```

The result matches [clip.spx](../benchmarks/cross-language-v1/thera/cases/clip.spx)
including the final LF. Its function IDs are `app.clip` and `app.main`.
Keep the resulting source and its IDs across subsequent renames.
The operation has no access to the rest of the project and cannot
determine if the namespace has already been used.

## Input and output

- The sole argument after `create` is a decimal output byte budget from
  1 through 16,777,216. The output also has an absolute 1 MiB cap.
  The input is at most 65,536 bytes including the header.
- The first line consists of the module name, one ASCII space, a stable
  ID prefix and LF. Both names use one to four dot-separated identifiers.
  Each part and each function name contains 1 to 63 ASCII letters, digits
  or underscores and cannot begin with a digit. The prefix cannot start
  with the reserved `core` segment.
- Put one to 64 ordinary, non-generic functions below the header. Each
  starts with `fn ` at column zero. Only printable ASCII and LF are
  accepted. Nesting of parentheses, brackets and braces is limited to 64.
  Do not include an explicit ID, annotation, comment, quoted literal,
  capability, import, type declaration, session or effect. Function names
  must be unique. All ordinary language rules apply. The standalone
  checker requires an entry function `fn main() -> i64`.
- The parser locates declaration starts. Each gets the supplied prefix,
  a dot and its name as an explicit ID. The normal checker validates
  the expanded source, then the formatter emits canonical bytes. The
  operation checks that exact output again, confirms the ordered identity
  inventory and requires a second formatting pass to be byte-identical.
- Exit 0 writes the complete module as plain text, like `compact-source-text`.
  Exit 1 indicates an input, verification, budget or I/O failure.
  Invalid arguments exit 2. Validation finishes before any source is
  written. As with other stdout routes, an I/O failure can interrupt a
  write. There is no execution, file mutation, project commit or grant
  of authority.

The [Rust implementation](../src/cli/editor_buffer/create.rs) uses
ordinary parsing to distinguish declarations. The earlier
[experimental Python tool](../scripts/graph_review/NEW_MODULE.md)
remains separately reproducible. The two routes share the measured
fixtures and have distinct admission checks. Use normal `.spx` source
for the full language.

The [integration tests](../tests/projections/editor_buffer.rs) cover
exact byte budgets, stable graph identities and attempted extra
declarations. Run `cargo test --locked -p semaprax --test projections editor_buffer_create`
for these cases alone.
