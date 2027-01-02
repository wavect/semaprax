# Project Program v1

Status: implemented for `check`, [`check --lint`](LINT-V1.md#projects-and-files-with-imports), `run`, `run --native`, `test`,
`build --target native` and `build --target web`. The gates are `project::program_link::tests` and
`tests/project.rs::program_main`. The [joined lint regressions](../tests/cli_check_routing_v1/lint_joined.rs) cover CLI advice and sampled refutations.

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

A same-provider group is an authoring shorthand, for example
`use function from shop.core { "shop.make" as make, "shop.total" as total };`.
The kind (`function`, `type`, or `protocol`) applies to every item. Each
quoted string is the complete persistent ID, each item needs an explicit
`as` alias, and a final comma is optional. Groups contain 1–64 items and the provider name has at most 256 UTF-8 bytes. The formatter
expands them into the ordinary one-per-line imports above, retaining comments.
Identity, alias collisions, visibility and provider checks are unchanged.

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

[Returned byte views](INLINE-BYTE-VIEWS-V1.md#import-a-helper) can cross
a source dependency through an imported `view_` helper. A local alias
may have any ordinary allowed name. Collisions preserve the provider's
helper status and the joined graph identifies it by persistent ID.
The caller holds the actual storage for the lifetime of the result.
For a [window](INLINE-BYTE-VIEWS-V1.md#return-a-window-at-caller-provided-offsets)
the signature also names two offsets. A consumer snapshots those values
at its own call site. The provider report records their argument positions.

A module in the Project can supply an ordinary function to the entry point and
a byte-view helper exclusively to the tests. The linker verifies the
complete Project first. When the smaller entry join retains helper
declarations but no application, it checks that selection for malformed
declarations and invalid uses, removes those unused helpers and verifies
the selected program. The full joined graph and revision retain the
authored helpers. A Project without a single application still fails.

## Lock and inspect a joined program

In the [bundled pipeline](../benchmarks/cross-language-v1/ailang/pipeline/bundled),
run these commands from the directory containing `semaprax.toml`.

```sh
semaprax lock . --write
semaprax lock . --verify
semaprax package instances . std.list.map --page-size 1
```

The same commands work with an independent provider. Use the template's
persistent ID, such as `gc.map`, even when the import has a local alias.
Projects admitted by the scalar linker retain the original
[Project Lock](PROJECT-LOCK-V1.md) and [image](SEMANTIC-IMAGE-FUNCTION-INSTANCES-V1.md)
wire formats. Only ordinary scalar-profile linker refusals `SPX-G172` and
`SPX-G174` allow the joined linker to try. All source, type, effect and
ownership checks still apply.

`lock` and `package instances` acquire their inputs once. After a scalar
refusal the joined linker takes the same held files, verified coordinates
and source bytes. All inputs are rechecked before that link, before the lock
callback and on return. A change between the two links gives `SPX-J102`, and
the command does not continue with the new files. Reuse ends with the
command. An existing lock or cursor never replaces verification, so each
instance page is a new invocation that verifies the inputs and builds both
checked graphs again. `package inspect`, contract verification, `run` and
`test` keep their own acquisition.

### Program Lock v1

`lock .` prints the exact bytes that `--write` stages beside the manifest
as `semaprax.lock`. The envelope has schema `semaprax.program-lock.v1`,
a canonical JSON payload, its byte length and a SHA-256 digest framed by
the schema and a zero byte, then the little-endian u64 length. The 1 MiB
file limit and staged writer are shared with Project Lock v1.

- The payload binds the compiler version, the exact held manifest, all
  consumer and resolved source bytes, package coordinates, verified
  Subject-v3 digests, exact subject files and required policy pins. This
  includes the selected bundled sources. Paths are relative to the project.
- It binds the entry program and the whole checked program containing
  the test roots separately. Both graph digests include checked calls,
  concrete generic instances, callback references and cleanup. The report
  also identifies permits, manifest capabilities, Web exports, test main,
  cases and laws.
- `--verify` repeats resolution and checking and compares exact bytes.
  A stale payload or modified envelope gives `SPX-J123`. An unreadable,
  malformed JSON or foreign-schema lock gives `SPX-J124`. Invalid inputs
  can fail earlier with their own diagnostic. Held paths and files are
  rechecked before the operation and on return. Drift after a successful
  publication gives `SPX-J103`.
- Verification is explicit. The lock grants no capabilities and makes no
  claim about execution, interface compatibility or proof. The separate
  contract lock, interface and comparison commands keep their own scopes.

### Verify list calls in a locked entry

`semaprax verify --contracts semaprax.toml --list-laws` takes the
[solver and scratch options](../scripts/graph_review/VERIFY-CONTRACTS.md#prove-map-and-filter-lengths).
It regenerates the joined lock and requires byte equality. The host retains
the lock and program inputs through verification and replay. It compares
the canonical entry projection with the checked entry graph and provides
the exact entry map and filter bindings to the solver. A test-only binding
can invalidate a stale lock but receives no entry proof. The result covers
the selected list laws and does not attest to unrelated program behavior.

### Program Instances v2

`semaprax.program-instances.v2` identifies the template's source module,
path and line. Its `lock_digest` is recomputed from held inputs even when
there is no lock file. Each row gives the derived instance ID, ordered
type identity keys, effects and separate `entry` and `test` flags.
Entry roots include main and Web exports. Test roots include test main,
cases and laws. These flags describe structural reachability. An untaken
branch may contribute a call.

`callback_targets` groups whole binding vectors by root and call context.
Each binding has a zero-based `argument`, a `target`, its `target_kind`
and a `resolution`:

- `exact`: this call context passes only this target if it runs.
- `possible`: a selection on the way had several targets. Conditions are
  not evaluated, so `if true` is also a selection.
- `unknown`: the analysis cannot follow the value. `target` is null and
  `reason` says why. No compatible function is offered in its place.

The analysis follows named functions, closures, immutable locals, `if`,
`match`, blocks, early `return`, forwarded parameters and functions that
return a callable. `producers` lists the calls that returned the value,
innermost first, with callee and source position. A closure target is the
revision-scoped identity of its creation site. Captured scalar values are
not reported. Two uses of one binding stay correlated: passing `chosen`
twice never mixes its targets. Two separate selections are combined
freely, also when they test the same condition.

`unresolved` lists reachable invocations without a known target and
compiler operations that take a callback. `callable_flow` is then `open`
for that root, and the page may omit instances reached through them.
A missing row proves absence only when the root is `closed`. Mutable
callable locals and affine or mutable closures are unresolved. A target
or instance that disagrees with its checked declaration, and a call that
the joined inventory does not support, give `SPX-G227`. The list-law
checker refuses an open entry and accepts only `exact` named callbacks.

`--require` checks the exact template and instance in the entry closure.
A test-only instance fails that check.

Results are sorted by instance ID. Use `--cursor` with the returned
`next_cursor`, the same template and the same page size. Cursors bind
the offset and lock digest. Stale or mismatched cursors give `SPX-G229`.
Page size is 1 to 128, default 32, with a 1 MiB CLI report ceiling.
Each traversal allows up to 4,096 states and 131,072 visited expressions,
256 alternatives per value, block or argument vector and 128 nested flow
steps. Exceeding a bound gives `SPX-G228` without a partial page.
The inventory supplies no image handles or execution authority.

Focused regressions live in [generic callback dependencies](../tests/project/generic_callback_dependency.rs)
and [joined instances](../tests/project/joined_instances.rs), including
[computed callbacks](../tests/project/joined_instances/computed.rs).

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

## Inspect the joined graph

Run `semaprax graph --joined PROJECT` with a directory or manifest to inspect
the checked program including its dependency and test modules. The ordinary
`graph PROJECT` command keeps its workspace behavior. The joined route
returns a single `semaprax.joined-project-graph.v1` document with `project`,
`revision`, `scope` set to `all_joined_modules`, `source_authority` and
`target_execution` both false, and the checked `graph`. For example,
`graph.option_instances` records the template, callback, concrete types and
instance for [Option adapters](FUNCTION-VALUES-V2.md#static-option-callbacks).
The revision belongs to the loaded project. Graph identities grant no
permission to edit source or execute code. A failed load, graph refusal
or document larger than 16 MiB produces no partial document.
