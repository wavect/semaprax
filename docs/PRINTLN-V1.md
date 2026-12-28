# Println v1

Status: implemented parse-level normalization with focused local source, graph, interpreter, native C11 and Core Wasm web package evidence.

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

A `string` field of a record that a name holds or borrows, as in
`println(sale.item)`, is read through `string_as_str(sale.item)` and stays in
the record. `let sale = Sale { … };` is such a name without a written type.
Neither the record nor the field needs an `@id`, except where the record holds a
`Vec`: such a read is `SPX-T266`.

The argument is one `string` or `str` whose type the file spells: a literal, a
call to a compiler-owned function or a function of the same file that returns
`string`, `arg_utf8`, `env_name_utf8`, `env_value_utf8`, `vec_str_at`, `string_as_str`, or a name declared as one
of these. A name is copied, not consumed, so it stays usable. A computed
`string` is consumed.

An `if` or `match` whose every value is one of these is such an argument too:
`println(if n > 1 { w } else { "one" })` prints a copy of the chosen text, and
the names in its branches keep theirs. A name that a branch itself binds is not
known here.

With a template and values, `println("{} of {}", n, name)` is
`println(string_format("{} of {}", n, name))`, with the fields, precision and
width of [`string_format`](STRING-PLUS-V1.md). A `string` name and the text field
of a record are copied here too.

A field may hold its value: `println("{n} of {name}")` is
`println("{} of {}", n, name)`, and `println("{x:.2} {}", f(n))` is
`println("{:.2} {}", x, f(n))`. The same holds in `print`, `eprintln`, `eprint`
and `string_format`. A value in a field is

- a name with what follows it: `{n}`, `{sale.item}`, `{pair.0}`, `{v[i + 1]}`,
  `{v.len()}`;
- a call or an arithmetic expression whose names the file has: `{len_of(v)}`,
  `{a + b}`. It has no blank at either end and no brace;
- either of them with a `?` behind it or a part of it, `{half(n)?}`, which leaves the
  function as it does behind the template.

Captured values keep their field positions even when adjacent arguments
are comparisons. For example, `println("{} {n} {}", 0 < a, b > (0))`
means `println("{} {} {}", 0 < a, n, b > (0))`. A comma between type
arguments, as in `first<i64, bool>(a, true)`, stays inside the call.

A text in such a value needs no `\`: `println("{ages["ann"]} {names.join(", ")}")` on
one line. A text that ends outside the brackets of a value ends the template.

`{{` and `}}` print one brace beside a value, and `println("{{n}}")` prints
`{n}`. A line without values prints every other text as it is: `{}`, `{n: 1}`,
`{"a": 1}`, `{1}`. A field of it with a name that stands nowhere else in the file
is `SPX-T204`, so `println("{nmae}")` does not print its typing error; the help
gives `{{nmae}}` for the text. A name that the file has, but not in this scope, is
an unknown variable as behind the template. `"{n}" + text` is no template.

Any other single argument, such as a number, a `bool` or a `char`, prints as in
a template: `println(n)` is `println("{}", n)`, and `fmt` writes it as one. A
value that `{}` refuses keeps that refusal. No argument, or several without a
template, is `SPX-T203`, and the help names the template. A file that declares
its own `println` keeps its meaning.

The module path does not bind a print function. For example, with
`module log.println;` and `let n = 7;`, `println("{n}")` prints 7
and `println("{{n}}")` prints `{n}`. Record field labels and local
names in other functions do not suppress a capture. An authored
function or import alias still takes precedence. The early parser
conservatively treats ambiguous names in the same function as bound.

## Standard error

`eprintln(text)` is the same line through `stderr_write`, under
`process.stderr.write`. It takes the same arguments, has the same result, and
repeats as `stderr_append` where `println` repeats as `stdout_append`. A file
that introduces the name `eprintln` keeps its meaning.

## Without the newline

`print(text)` is `println(text)` without the newline, and `eprint(text)` is
`eprintln(text)` without it. Everything else is the same: the arguments, the
result (the byte count), the effect, which a single file may leave out, the
budget of a run, and the way a write that repeats becomes an append. `fmt`
keeps the call. A file that introduces the name `print` or `eprint` keeps its
meaning.

```text
print("total: ");      total: 42
println("42");
```

The value of `main` is not printed in a file that prints, so after
`print("done")` the output is `done`, without a newline.

## Authority

The rewrite of `println` grants nothing: the call it means needs the effect.

### A file that prints needs no declaration

A file may leave the two output effects out. The parser writes them, and `fmt`
prints the explicit form, so canonical text always shows the authority:

```text
module app.hello;                 module app.hello;

fn greet() -> i64                 permit { process.stdout.write }
{
    println("hello");             fn greet() -> i64
    0                                 uses { process.stdout.write }
}                                 {
                                      println("hello");
fn main() -> i64                      0
{                                 }
    greet()
}                                 fn main() -> i64
                                      uses { process.stdout.write }
                                  {
                                      greet()
                                  }
```

The rule, in `src/parser/implied_output.rs`:

- Only `process.stdout.write` and `process.stderr.write` are implied. A call
  of `stdout_write`, `stdout_append`, `stderr_write` or `stderr_append` brings
  its effect; `println` and `eprintln` are such calls. Arguments, the
  environment, files, the network, standard input and the clock stay declared
  by hand, [once in the `permit`](#a-permit-once).
- A function gains the effect in its `uses` when it makes such a call, or
  calls by name a function of the file that needs the effect. This reaches
  every caller up to `main`, as `SPX-E102` demands.
- The module `permit` gains each of the two effects that a function of the
  file then has in its `uses`, written by hand or by the parser. A file that
  has a `permit` keeps it and gains the missing entry.
- Each such file was refused before, with `SPX-E102` for the missing `uses`
  or `SPX-E101` for the missing `permit`, so no accepted program changes, and
  a file in the explicit form parses as it did.
- Methods of a class and calls through a function value are not followed;
  they keep `SPX-E102`, whose help shows the exact line to add.

The permits that result select how the file runs, as they do when written by
hand: a file with a permit is a command, and the value of `main` is its exit
status (`docs/TEXT-TOOLKIT-V1.md`).

A Project admits canonical text only, so a module of a Project carries the
explicit form. A module that writes output without the declaration is refused
with `SPX-G170`, and the help names the route and what it writes: run
`semaprax fmt <project-directory-or-manifest>`, which adds
`permit { process.stdout.write }` at module level and
`uses { process.stdout.write }` between the signature and `{` of each function
it lists. Adding the two lines by hand is not enough where the module spells
`println`, because the canonical text of a Project also writes that call out;
`fmt` does both. The parser sees one file: a function of another module that
calls the printing function keeps `SPX-E102` and `SPX-E101`, whose help shows
the two lines for that module.

### A permit once

Every other effect needs the `permit` that the author writes. That line states
the authority of the file, and nothing adds to it. A function without a `uses`
line gains the permitted effects that its calls need, by the same rule through
every caller up to `main`, and `fmt` prints the lines:

```text
permit { process.args.read }      permit { process.args.read }

fn main() -> i64                  fn main() -> i64
{                                     uses { process.args.read }
    i64_from_usize(args_len())    {
}                                     i64_from_usize(args_len())
                                  }
```

- An effect that the `permit` does not name stays `SPX-E102`.
- A `uses` line written by hand is a narrower promise. It is not widened, except
  by the two output effects, and a call beyond it is `SPX-E102`.
- Each such file was refused before with `SPX-E102`, so no accepted program
  changes. A Project carries the printed form, as above.

The `SPX-E101` and `SPX-E102` help shows the exact line to add, or the exact
replacement when the file already has a `permit` or `uses` set.

## The result

`println(text)` has the value of the write: the `usize` byte count, newline
included. As a statement it discards that count. This hides no failed write. A
write that exceeds the budget fails the run, and nothing of that write is
published. In a single file this also holds for one text that is longer than the
whole budget. A write that the operating system refuses ends the process with an
error. Earlier output [stays](#when-output-appears).

## Repeated writes

A program may print as often as it needs, also in the body of a loop and in
functions that a loop calls:

```semaprax
module app.count;

permit { process.stdout.write }

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    println("start");
    for i in 0..3 {
        show(i);
    }
    println("done");
    0
}

@id("app.show")
fn show(value: i64)
    uses { process.stdout.write }
{
    println("value " + string_from_i64(value));
}
```

When `main` prints and some path of the file writes twice to one channel, or
once to each in a file that spells `println` or `eprintln`, or a
loop body writes or calls a function that writes, the writes of the file become `stdout_append` and
`stderr_append`, and the text of the program has those names. `fmt` keeps
`println(text)` and `eprintln(text)` as they are written and prints a write
that is no such line by its name. In a Project, `fmt <dir>` prints every write
by its name, the text a Project admits. A file with at most one
write per path keeps `stdout_write` and its graph. The rule covers `println`,
`stdout_write` and `stderr_write` in files whose permits are a subset of
`fs.read`, `process.args.read`, `process.stderr.write` and
`process.stdout.write`.

| Question | Answer |
| --- | --- |
| Order | Program order, also between stdout and stderr |
| Budget | 16,777,216 bytes per run for stdout and stderr together with `semaprax run`, on the interpreter and in native C11, and in the default Web package; 65,536 in `text-toolkit-v1` |
| Over budget | The run fails with `semaprax.command-output.v1` code 1 |
| A later statement fails | The earlier lines [stay](#when-output-appears) |

The specifications fix one write per path as a capacity rule, so that
`stdout_write` needs no failure; it is not a publication or security rule. The appends are the
existing operations with a failure, from the
[line-command profile](PROJECT-MANIFEST-V1.md#additive-project-manifest-v7-line-command-profile);
single files now admit them too.

Still refused:

- a write in a loop condition, also through a call (`SPX-T269`);
- a method in a loop body when the receiver's class holds more than Copy
  scalars ([rule](WHILE-LOOPS-V1.md#class-methods), `SPX-T252`);
- `stdout_write` next to an authored `stdout_append` on one path (`SPX-T269`);
- repeated writes in a file whose `main` does not print, and in a
  `source-command.v1` Project. `source-command.resource-output.v1` admits them.

A function that calls itself, directly or through others, repeats its writes, so
they become appends too. The budget of the run bounds them, and the limit of
256 nested calls bounds the recursion. Methods of one name in several classes are
told apart by the class of the receiver: a parameter, a `let`, a constructor, a
field or a call result. Where it comes from something else, such as a loop item or
a `match` binding, a recursion through that call stays `SPX-T269`.

## When output appears

`semaprax run`, `run --native` and an executable that `build --target native`
makes from a single file publish each completed write at once, not at the end
of the run (#3039). A write that fails its budget check publishes nothing of
itself.

| Stdout is | A write leaves the program |
| --- | --- |
| a terminal | at once |
| a pipe | at once when it has a line break; text without one waits for the next line break, 65,536 bytes or the end |
| a regular file | in blocks of 65,536 bytes, and at the end |

- Stderr never waits, and what stdout holds goes first. Both channels
  therefore keep the order of the program, also in one file or terminal.
- What the program printed stays when it fails later. Before it exits or
  reports a failure, it writes what it still holds.
- An interrupted run (Ctrl-C, `SIGTERM`) keeps what it printed. A native
  program writes the rest of a block to the file first. The interpreter writes a
  block at the latest 50 ms after the line, so a signal sooner than that loses
  it. `SIGKILL` always loses a held block.
- When stdout takes no more bytes, the program ends at that write with status 1
  and says so. A closed pipe, as in `semaprax run app.spx | head -1`, ends it
  without a message.
- On Windows a native program treats a file like a pipe, and so does the
  interpreter.

After the report of a failed run, one more line on stderr says how much it had
printed:

```text
  published before the failure: 2 lines (13 bytes) of output
```

There is no line when nothing was printed. Both channels are counted, and text
after the last line break is a line. The report itself is not counted. A run
that is repeated to measure its steps prints nothing the second time, and
neither does the replay that locates a native failure.

These keep the
[success-only rule](BOUNDED-STDOUT-TRANSCRIPT-V1.md#semantic-transcript) and
publish all output at the end or none:

- `semaprax run --json`: the envelope holds both channels, empty after a failure.
- `semaprax test`: its report of a failed case has the line
  `not published: 2 lines (13 bytes) of output; a failed run publishes no output`.
- Every Web package, also the [ones above](#engines): the call returns the bytes.
- Every command profile of a Project, because each specification promises output
  only after success: `useful-data-command.v1` and `.v2`, all
  `language-command-io` profiles, `line-command-io.v1`,
  `network-command-io.v1`, `https-command-io.v1` and the filesystem,
  environment and process profiles built on them, `source-command.v1`,
  `source-command.resource-output.v1`, `source-command.selected-file.v1` and
  `source-command.selected-file.resource-output.v1`. This includes their
  `network-run` and command-policy runs.
- `semaprax run <project>` evaluates an entry without effects, so it has no
  output but the value of `main`.

## Engines

A file that permits only `process.stdout.write` runs in the
[command-line profile](TEXT-TOOLKIT-V1.md#command-line-programs) on the
interpreter and with `run --native` or `build --target native`, so records
and helpers with text parameters work. Like every file with a permit it is a
command: the value of `main` is the exit status and is not printed, so a
`main` that only prints ends with `0`. [One table](TEXT-TOOLKIT-V1.md#exit-status-and-the-value-of-main)
states the rule for every single file.

`build --target web` builds a file whose permits are only
`process.stdout.write` and `process.stderr.write`:

```sh
semaprax build app.spx --target web -o web
```

The page shows stderr, stdout and the value of `main`. After a failure it shows
`Failed:`, the message and the status instead, and no output. A program that
loads the package reads the bytes of the last call with `output()`; after a
failed call they are empty, and so they are for a program that permits output
and writes none:

```js
const { instance, output } = await instantiateBytes(bytes);
const value = instance.exports.semaprax_main();
const { stdout, stderr } = output();
```

A call that writes over 16,777,216 bytes ends with `semaprax.command-output.v1`
code 1, also for a single text. A text of this package holds up to 16 MiB, and
all live values together 64 MiB.

A file that also permits `process.args.read`, `process.stdin.read`, `fs.read`,
`process.environment.read` or `clock.read` takes its [input](TEXT-TOOLKIT-V1.md#input-files-and-environment-of-a-web-package)
as options of `instantiateBytes`.

To call functions other than `main`, use the
[`text-toolkit-v1` web package](WASM-TEXT-TOOLKIT-V1.md#program-output):

```sh
semaprax build app.spx --target web --profile text-toolkit-v1 --export app.main -o web
```

Neither module has console access. In this package, a successful `call` returns the bytes, and the
page or the Node program publishes them, stderr first:

```js
const outcome = api.call('app.main');
if (outcome.kind === 'success') {
  process.stderr.write(outcome.stderr);
  process.stdout.write(outcome.stdout);
}
```

`outcome.value` is the value of the function; the caller decides whether to
print it. Order within a channel and budget are the same, also for
writes in functions that a loop calls. A failed call returns no output. One text over the budget, however long,
ends with `semaprax.command-output.v1` code 1 on every engine. By default a
module holds at most 16 MiB of text at a time and builds at most 64 MiB; beyond
that it ends with the capacity outcome `live_bytes` or `cumulative_bytes`. An
embedder can [lower these limits](WASM-TEXT-TOOLKIT-V1.md#program-output).
`println(text)` holds the text three times.

Still refused on Core Wasm:

- every other package and a file with further permits such as `fs.write`, with `SPX-W116` and
  help that names both packages;
- a file with a function that takes a resource, with `SPX-W116` that names the function;
- in the profile, functions with effects other than `fs.read`, `process.stderr.write` and
  `process.stdout.write`, such as `args_len` (`SPX-W111`);
- in the profile, values outside it, such as `Vec` and a name bound to a static
  `str"..."` (`SPX-W111`).

The owning gates are `language::println`, `language::printing_programs` and
`language::printing_web`.
