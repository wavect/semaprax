# Checked entry expressions and batches

Use `semaprax editor-buffer sketch` when creating one new standalone
program with a short entry expression. A separate editor or tool can
supply the command. The only program input comes from stdin.

```sh
semaprax editor-buffer sketch <<'END'
probe app
fn clip(x:i64,limit:i64)->i64{if x>limit{limit}else{x}}
return clip(27,21)
END
```

This produces [clip.spx](../benchmarks/cross-language-v1/thera/cases/clip.spx)
on stdout. The final `return` line is a request to create `fn main() -> i64`
with the supplied tail expression. It is editor input only. The canonical
program uses ordinary SEMAPRAX syntax.

## Admission

The [creation profile](EDITOR-CREATE-V1.md) applies with these refinements.

- Start with a module name and an unused stable ID prefix separated by
  one ASCII space, followed by LF. Add zero to 63 helper functions. Name
  each helper exactly once. An explicit `main` would duplicate the generated
  entry and is refused.
- The last line starts in column zero with `return ` and contains one
  nonempty, semicolon-free expression. It may have a final LF. Helpers
  and the expression must each have balanced delimiters. The expanded
  entry counts toward the 64-function and 64-level nesting limits.
- The compiler inserts the entry, validates the entire program, formats
  it and checks the exact canonical bytes and ordered identities again.
  Nothing executes. The operation reads no source path and writes no file.
  A project must check that its chosen identities are available.

## Batches

```sh
semaprax editor-buffer sketch-batch <<'END'
probe app
return 42
---
probe app
return 43
END
```

Separate independent members with a line containing exactly `---`,
using LF. Neither outer separators nor empty members are accepted.
The compiler treats the programs as separate alternatives. They can
reuse names and IDs across members, and cannot call one another.
Do not install them as a single module.

| Operation | Members | Successful stdout |
| --- | ---: | --- |
| `sketch` | 1 | Canonical UTF-8 module with final LF |
| `sketch-batch` | 1–16 | One length line followed immediately by that many bytes of canonical source for each member in input order |
| `sketch-check` | 1–16 | `ok N` and LF, where N is the number checked |

A length line consists of the shortest decimal byte count followed by
LF. Each count includes the module's final LF and excludes the length
line itself. There is no padding, count header or extra separator.
Consumers must check that exactly the expected frames were received.

The entire input is limited to 65,536 bytes including separators. The
staged output is limited to 1 MiB including any length lines. Check-only
mode enforces the batch limit even though it emits just the count.
It gives no source, identity, digest or execution receipt. Use
[create](EDITOR-CREATE-V1.md) for a caller-specified output budget
or a complete entry body.

Invalid arguments exit 2. Invalid UTF-8, excessive input, a rejected
member or an output failure exits 1. The first rejected member has a
one-based index on stderr. No source is sent before the entire request
passes. As with other stdout routes a disconnected writer can interrupt
delivery. Success exits 0.

[Tests](../tests/projections/editor_buffer/sketch.rs) cover canonical
bytes, frame order, entry injection, argument bounds, and failed first,
middle and last members. Run `cargo test --locked -p semaprax --test projections editor_buffer::sketch::`.
