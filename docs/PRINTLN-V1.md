# Println v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

`println(text)` writes one text and a newline. The effect stays declared and
visible:

```semaprax
module app.hello;

permit { process.stdout.write }

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let name = "Ada";
    println("hello " + name);
    0
}
```

It is a spelling of the existing write. Canonical text prints the explicit form,
here for a `string` named `text`:

```text
{
    let line = string_concat(string_from_str(string_as_str(text)), "\n");
    let view = string_as_str(line);
    stdout_write(str_as_bytes(view))
}
```

## Arguments

The argument is one `string` or `str` whose type the file spells: a literal, a
call to a compiler-owned function or a function of the same file that returns
`string`, `arg_utf8`, `vec_str_at`, `string_as_str`, or a name declared as one
of these. A name is copied, not consumed, so it stays usable. A computed
`string` is consumed.

Any other argument keeps `SPX-T203`, and the help names `let text: string = …;`
and `string_from_i64(n)`. A file that declares its own `println` keeps its
meaning.

## Authority

The rewrite grants nothing. Without the permit or the effect, the ordinary
`SPX-E101` and `SPX-E102` help shows the exact line to add, or the exact
replacement when the file already has a `permit` or `uses` set.

## The result

`println(text)` has the value of `stdout_write`: the `usize` byte count,
newline included. As a statement it discards that count. This hides no failed
write, because [`stdout_write`](BOUNDED-STDOUT-TRANSCRIPT-V1.md) has no failing
result: it adds the complete text to the staged output or the program is
refused before it runs. Physical output happens after `main` settles, and a
failure there fails the process with an error.

## Limits

The [transcript rules](BOUNDED-STDOUT-TRANSCRIPT-V1.md#static-admission-and-bounds)
apply unchanged. One path writes once, outside loops, so a second `println`
reports `SPX-T269`. Join the lines first: `println(first + "\n" + second)`.

## Engines

A file that permits only `process.stdout.write` runs in the
[command-line profile](TEXT-TOOLKIT-V1.md#command-line-programs) on the
interpreter and with `run --native` or `build --target native`, so records
and helpers with text parameters work. It takes no arguments. After
its output it prints the value of `main` on its own line, like a program without
permits, and exits with 0. With a further command permit, the value of `main`
is the exit status instead.

Core Wasm packages refuse programs that print, in either form. They would need
an entry point that publishes the staged bytes to the page or to Node, and
lowering of the owned text that `println` builds.

The owning gates are `language::println` and `language::printing_programs`.
