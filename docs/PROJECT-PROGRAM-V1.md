# Project Program v1

Status: implemented for `check`, `run`, `run --native`, `test`,
`build --target native` and `build --target web`. The gates are `project::program_link::tests` and
`tests/project.rs::program_main`.

Audience: people and agents who write a program in several files, and compiler
contributors.

A Project without a `profile` is linked by the scalar contract
([Project Manifest v1](PROJECT-MANIFEST-V1.md)): Copy scalars between functions
and no effects. Where that contract refuses the modules with `SPX-G172` or
`SPX-G174`, the compiler joins them into the one program that a single file
with the same declarations would be. That program may print, read its
arguments, files and the environment, and use every type and generic function
of the language. No manifest key selects it.

```semaprax
module shop.app;
use function @id("shop.make") from shop.core as make;
use type @id("shop.row") from shop.core as Row;
permit { process.args.read, process.stdout.write }
```

## What stays the same

A Project that the scalar contract links, and each Project with a `profile`,
keeps its graph, its artifacts and its output byte for byte. An error with any
other code is reported as before; nothing is joined to avoid it. The joined
program passes the same verifier, interpreter and backends as a single file,
with the same step budget and limits
([Text Toolkit v1](TEXT-TOOLKIT-V1.md)).

## Rules

- **Names.** `use` finds a declaration by its `@id`. Two modules may use one
  name for different things: each keeps its meaning. A name of another module
  is unknown without its `use`.
- **Types.** A module imports each type that an imported signature shows, and
  the parent of an imported class. The help gives the missing line.
- **Authority.** A function uses only what its own module permits. The two output
  effects need no `permit` in a module ([println](PRINTLN-V1.md)). The `permit`
  of the entry module names the authority of the whole program: a module that
  the entry reaches may not permit more. `fs.write` and
  `process.environment.read` still need `--allow-write` and `--allow-env`.
- **`main`.** The entry module and the test module may have one. With a `permit`
  in the entry module the value of `main` is the exit status, 0 to 255; without
  one `run` prints it.
- **Places.** A diagnostic and a run-time failure name the file and the line of
  the module.
- **Exports.** Each identity under `web` names an own function with Copy
  scalars.

`run` takes `-- <arg>...`, `--native` and the `--allow-*` flags for a Project.
With one of them a scalar Project is linked as a program too.

## Dependencies

A module may import from the packages under `[dependencies]`: `std.*` from the
compiler, another package from the subjects that `[dependency-sources]` lists.
These are the sources that the scalar contract authenticates; joining fetches
nothing and reads no other file.
The linker parses all offered modules before following the Project's imports.
An unused malformed source still fails. Only the first provider of a module
name contributes imports to this traversal. All selected sources, including
duplicates, reach the subsequent checks in their original order.

- Only the functions that the Project can reach are joined, with the types of
  their modules. The laws and the `test_` functions of a dependency do not run
  here.
- A dependency has no authority of its own. Its module permits what its
  functions use, and the `permit` of the entry module names each effect of a
  function that the program can reach. An effect that it does not reach needs
  no `permit`.
- The functions of `std.collections` and `std.mem` are other names for
  `vec_push`, `box_new` and the like. The call becomes that operation, so a
  report shows its name.
- What a single file cannot do, a dependency cannot do here either: `file_read`,
  which `std.fs.read` calls, is `SPX-T273`, and `process.execute` is refused at
  the `permit`. `file_read_text` works.

## Tests

`semaprax test` runs the `main` of the test module and each `test_` case and
[law](FILE-LAWS-V1.md) of every module, also of the entry module. It is the
test of a single file: a case has only the inputs that it
[declares](PROJECT-TEST-CASES-V1.md), the report is
`semaprax.declared-input-tests.v1`, and `--target native` or `wasm` runs the
compiled cases. A `main` that runs as a test needs an `@id`. A Project test
has no clock provider. Selecting a case with `@given_clock` is `SPX-P131`
even if the Project permits `clock.read` for ordinary runs.

`--list`, `--case`, `--if-revision`, `--json`, `--brief`, `--lines` and
`--summary` select as in [another Project](PROJECT-TEST-SELECTION-V1.md), with
its report and these differences:

- `module` and `main` name the test module; the cases may stand in any module.
- A case that returns 0 and misses an `@expect_…`, or reads a file that it does
  not declare, has the outcome `{"kind":"test_failed","reason":…}`.
- A case with several answers for one input has one row. It states the first
  failed run, with its answers in `given`.

`--affected-by` checks its identities and runs the whole suite, since nothing
tracks what a change can reach here. `--coverage` is refused with `SPX-F118`.

## What a build leaves out

`build --target native`, `build --target web` and `run --native` of a file or a
joined Project first take the whole verified program. Where the target refuses
it, functions with `yields`, imports of Rust code, uses of a `StdinReader` and
everything that mentions one of them are left out, unless `main` or an exported
function reaches one: then the refusal stays. The manifest of a Web package
names the revision of the whole source. A build with `--certify` leaves nothing
out, because its receipt claims a whole file.

`run` in the interpreter leaves out the same functions of a program that permits
effects, and refuses a `main` that calls a function with `yields` before anything
runs (`SPX-F102`). `test` of a file or a joined Project leaves out what the test
does not reach, on every target, also where `main` reaches it.

## Web package

`semaprax build --target web` writes `<name>-web`, or the directory of `-o`,
which must not exist. The manifest says which package it is:

- `web` names only the `main` of the entry module: the page of the whole program,
  as `--target web` builds it from a single file (`semaprax.web.v3`). `index.html`
  shows the output and the value of `main`. In Node.js `instantiateBytes(bytes,
  { args: ["a"] })` of `semaprax.js` gives `instance.exports.semaprax_main()` and
  `output()`. The modules may permit `clock.read`, `fs.read`,
  `process.args.read`, `process.environment.read`, `process.stderr.write`,
  `process.stdin.read` and `process.stdout.write`.
- `web` names another function: typed bindings of the functions that it names
  (`semaprax.web.v4`), as `--export` builds them from a single file. The package
  holds only the functions and types that those reach, and `graph_revision`
  is that of this part. They take no effects and no texts, whatever `main`
  does.

## Texts for an imported function

`replace_all("a-b", "-", "+")` lends its texts where a parameter is a
`borrow str`, as in one file. A Project admits explicit text only, so
`semaprax fmt` of the Project prints `replace_all(str"a-b", str"-", str"+")`, and
`string_as_str(name)` for a name of a `string`. It knows the functions of the
Project and of `std.*`, with or without a `profile`. Before that `fmt`, and for a
function of another package, the argument is `SPX-T205`, whose help shows the
literal form.

## Refused

| Form | Diagnostic | What works |
| --- | --- | --- |
| an effect that no single file has, such as `network.connect` | `SPX-G172` | a `profile` |
| `build --target web` of a program that uses `fs.write` | `SPX-W114`, `SPX-W116` | `run`, `build --target native` |
| a function under `web`, not `main`, that reaches an effect or a record with a text | `SPX-W115`, `SPX-W116` | only `main` under `web` |
| `build --target npm`, `oci` or `rust` | the scalar refusal | `build --target web`; or modules within the scalar contract or a `profile` |
| an `interface`, an `agent`, native law sources, modules that import each other | the ordinary refusal | separate files or a `profile` |

The editor, the semantic workspace and the Project graph commands still show
the scalar refusal for such a Project.
