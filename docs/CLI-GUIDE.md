# Using the SEMAPRAX CLI

Status: public beta user guide.

Audience: language users running the compiler locally or from automation.

> New to the CLI? The user-facing [Semaprax Handbook](../handbook/README.md)
> covers everyday commands in its [First project](../handbook/getting-started/first-project.md)
> and [Cheatsheet](../handbook/reference/cheatsheet.md) pages. This guide
> remains the complete command reference.

Use `semaprax` for ordinary source and project work. A source checkout can
also build `semaprax-full`, which adds private host-backed operations. See
[Install](INSTALL.md) if a command is missing from your binary.

## Find the exact command shape

Start with the short command overview:

```sh
semaprax --help
```

List every command your installed binary accepts:

```sh
semaprax help all
```

Get a compact authoring guide without a source checkout:

```sh
semaprax help language
```

Read the complete compiler-checked language card explicitly:

```sh
semaprax help language all
```

Look up a diagnostic code or list the codes with short help:

```sh
semaprax help diagnostic SPX-T208
semaprax help diagnostic codes
```

Codes are exact and case-sensitive.

Find standard-library functions and their contracts:

```sh
semaprax help library
```

Ask for one entry when you know its name:

```sh
semaprax help library compare
semaprax help library std.core.compare
```

Read one language-card topic:

```sh
semaprax help language topics
semaprax help language scalars
semaprax help language ownership
```

Find a canonical declaration example. A kind returns its smallest example;
`path#stable-id` distinguishes repeated identities:

```sh
semaprax help shapes
semaprax help shapes record
semaprax help shapes calculator.add
semaprax help shapes examples/calculator.spx#app.main
```

Check the accepted arguments for one command:

```sh
semaprax check --help
semaprax build --help
semaprax help context
```

The standalone binary omits private host commands. If help does not show a
command, confirm which binary you installed before debugging the project.

## Work on one source file

A short edit loop:

```sh
semaprax fmt examples/meaning.spx --check
semaprax check examples/meaning.spx
semaprax run examples/meaning.spx
```

When reading part of a report through a pipe, expect the producer to exit
with status 1 if it detects the closed pipe. Ordinary `check`, `check --lint`,
`check --type-detail` and `graph` stop at that write without printing a panic
or a later completion row. Other write failures report `SPX-I101` if stderr
is available. A missing report from a command with effects cannot tell you
whether it committed. Check the resulting state before retrying.

By default, single-file `run` evaluates `@id("app.main")` in the bounded
reference interpreter, not a generated executable. Set `--max-steps` and
`--max-bytes` to control limits and `--json` for machine-readable results.
`--step-profile N` prints the `N` functions with the most interpreter steps to
stderr ([step profile](INTERPRETER-V1.md#step-profile)).
`--call-trace N` prints the first `N` function entries and exits of one source
file in order, without values ([call trace](INTERPRETER-V1.md#call-trace)).
When the step budget runs out, the message names the `--max-steps` value the
program needs, if a few seconds suffice to measure it. The largest value is
160,000,000; a program that needs more runs with `--native`, which has no step
budget. The message names that largest value as a way out only while a larger
budget is possible and not known to be too small.
Without `--max-steps` the budget of `run` is that largest value, and a case of
`test` has 10,000,000 steps, and
[more when it reads input](TEXT-TOOLKIT-V1.md#steps-and-input).
Choose `--native` to run the generated C11 executable. The exact
`permit { process.stdout.write }` profile has a bound on its output, which
appears while the program runs.
A file that permits `fs.read`, `process.args.read`, or `process.stderr.write`
is a command-line program: `semaprax run tool.spx -- input.txt` passes the
arguments after `--`, [publishes each write at once](PRINTLN-V1.md#when-output-appears), and
exits with `main`'s result ([Text Toolkit v1](TEXT-TOOLKIT-V1.md)).

For development builds, choose the smallest response that answers your question.

| Question | Read-only command | Important limit |
| --- | --- | --- |
| How do I expand a compact scalar answer? | `semaprax source-packet unpack < answer.json` | [Check the chosen file in its project](SOURCE-PACKET-V1.md). |
| What would the formatter change? | `semaprax fmt examples/meaning.spx --check --edits` | [Verify the source before applying edits](RATTLE-FOURTH-REVIEW.md). |
| Can I preview the project together? | `semaprax fmt examples/source-command-project --check --batch` | [Keep the whole input set](RATTLE-FIFTH-REVIEW.md). |
| How do I retrieve repeated errors with their locations? | `semaprax check examples/meaning.spx --diagnostics runs` | [Expand runs](DIAGNOSTIC-WRITER-V1.md#single-source-diagnostic-runs) and follow `next` until null. |
| Which errors share this code? | `semaprax check examples/meaning.spx --diagnostics 4 --code SPX-T202` | [Check the global counts](DIAGNOSTIC-WRITER-V1.md#single-source-check-pages) even on an empty page. |
| Does the manifest allow OCI? | `semaprax check examples/source-command-project --targets --target oci` | [Expect SPX-J122](RATTLE-SEVENTH-REVIEW.md) for this native-only project. |
| What in the source blocks a target? | `semaprax check examples/calculator-project --targets --target native --explain` | [Source only](BACKEND-BLOCKERS-V1.md#limits): tools and hosts stay `unobserved`. |

Use `fmt <file> --check` to report formatting changes without writing, or
`fmt <file>` to write canonical source. Both accept a project directory or
`semaprax.toml`. For projects, `fmt . --check` lists differences in manifest
order. `fmt .` parses every file before rewriting any. Write-capable formatting rejects path aliases
with `SPX-J102`. The formatter keeps `//` comments; the
[comment contract](CANONICAL-COMMENTS-V1.md) defines exact placement.

To review or edit long expressions, use `fmt --readable <input>`. It breaks lines
over 100 characters. Add `--print` to read the result without writing. While you
edit a project in this layout, `check --readable <dir>` checks it without
writing and reports positions in your text. Run `fmt <input>` before every other
project command, because those admit the canonical text only.
See the [readable layout](CANONICAL-COMMENTS-V1.md#readable-layout).

Inspect checked meaning by stable identity:

```sh
semaprax graph examples/meaning.spx
semaprax context examples/meaning.spx app.main --depth 1
semaprax context examples/calculator-project calculator.add --direction both --depth 1 --max-bytes 2048 --max-nodes 16
```

Choose `graph` for the whole checked graph or `context` for a bounded answer
about one identity. Both return deterministic JSON without changing source.
Project inputs authenticate cross-file context. Project `context` and `impact`
also follow calls inside one file, with one edge for each caller and callee;
such an edge has the same `caller_path` and `target_path`. Project `context` does not
accept single-file `--filters`; its compact schema still records revision,
traversal, and truncation.

Search declarations by what they are, what they use, and what they call:

```sh
semaprax query examples/meaning.spx --kind function --effect clock.read
semaprax query examples/meaning.spx --calls math.add --json
semaprax query examples/calculator-project --id calculator.add
semaprax query examples/calculator-project --calls calculator.add
```

Each match includes a checked declaration's identity and canonical header.
`--calls <id>` finds callers; `--called-by <id>` finds callees. Project queries
search every authenticated source, for calls inside a module and across
modules, without transferring the whole graph.

Render the module's documentation from the same checked facts:

```sh
semaprax doc examples/meaning.spx
semaprax doc examples/meaning.spx --json
semaprax doc examples/calculator-project --max-bytes 4096
```

`doc` renders checked declarations, signatures, contracts, effects, and source
comments. `--json` returns the same facts as a `semaprax.doc.v1` document.
`--max-bytes` prints one overview of the project within that budget.
See [Documentation projection](DOC-PROJECTION-V1.md) for the exact schema.

Replay an evidence capsule without granting it write authority. Its `schema`
selects the verifier:

```sh
semaprax patch-evidence examples/meaning.spx change.spatch > evidence.json
semaprax verify examples/meaning.spx change.spatch evidence.json
semaprax verify semaprax.toml image.json
```

Inspect an agent definition without running it:

```sh
semaprax agent inspect agent.json
semaprax agent inspect agent.json --profile
semaprax agent client examples/browser-agent/semaprax.toml --agent everyday.v2.agent
```

[Unified CLI v1](UNIFIED-CLI-V1.md) lists the admitted capsule schemas and
the fail-closed selection codes.

## Work on a project

From a project directory, you can omit `semaprax.toml`. Name it explicitly in
scripts or when working from another directory:

```sh
semaprax check semaprax.toml
semaprax test semaprax.toml
semaprax test semaprax.toml --coverage
semaprax run semaprax.toml
semaprax build semaprax.toml --target web -o dist/web
semaprax lock semaprax.toml
```

`--coverage` lists the functions and branches the tests did not run, by file
and line ([coverage](PROJECT-TEST-CASES-V1.md#coverage)).

For the native-only Project v26 and v28 source-command profiles, the ordinary
interpreter test route retains `SPX-F102`. Use the explicit native target to
compile and run the authenticated test module's `main` and selected named
cases. Library Projects accept the same target:

```sh
semaprax test semaprax.toml --target native
semaprax test semaprax.toml --target native --json \
  --native-timeout-ms 30000 --native-max-output-bytes 131072
```

Native tests default to a 10,000 ms timeout and a 65,536-byte combined
stdout/stderr limit per root. The configurable maxima are 600,000 ms and
1,048,576 bytes. Native tests do not accept interpreter `--max-steps` or
`--max-bytes`; see [Project Native Tests v1](PROJECT-NATIVE-TEST-V1.md).

A directory operand selects its `semaprax.toml`, so `semaprax run .` works.
Only `--manifest-path` is taken literally.

Check scoped help before choosing a target: standalone and full toolchains
have different target catalogs. Commands listing `--json` offer structured
output for automation.

| Input | Targets |
| --- | --- |
| Source file | `native`, `native-callable`, `web`, `wasm` |
| Project | `native`, `web`, `wasm`, `npm`, `oci`; full toolchain also offers `rust` |

`wasm` is an alias for `web`; both create a package directory with `app.wasm`,
not a bare Wasm file. `oci` currently accepts only the Project v1 scalar
profile and publishes an offline OCI Image Layout; see
[OCI Deployable Artifact v1](OCI-DEPLOYABLE-ARTIFACT-V1.md). `-o` and
`--output` mean the same thing.

Without a target, source files build as `native` beside the source and
projects build as `web` inside the project. Use `-o` when you want an explicit
destination. `build --json` reports `status`, `target`, `product`, and
`output`; native-callable bundles also report `manifest_sha256`.

Explicit single-file build outputs must be new. An existing path fails with
`SPX-I307`. Builds do not merge into an existing directory or overwrite source.

For a local tool running a verified single-file program without permits, use
`semaprax build <file> --target native --profile native-status-v1 -o <fresh-path>`.
The generated executable writes one `semaprax.status.v1 <domain> <code>` line
to stderr before the ordinary failure diagnostic. The code is unsigned decimal
and comes from the resolved status at the public failure boundary. For example,
`semaprax.arithmetic.v1` uses 4 and 5 for division by zero and signed overflow,
and 6 and 7 for the corresponding remainder failures. Successful executions
keep stdout unchanged and emit no status. Check the process exit as well
(70 contract, 71 arithmetic, 73 operation). A crash, exit 72, missing line or
contradictory report is inconclusive. This profile requires the scalar runtime
reporter and excludes projects, exports, development builds and certificates.

For a short edit cycle, `build <file> --target native --dev` compiles the
generated C with `clang -O0` instead of `-O2`. It works only for one source
file without `--profile`. The checks and the output rules stay the same. The
executable is slower and needs more stack, so build without `--dev` to ship or
to measure a program. See [Development builds](WORKFLOW-PROFILING-V1.md#development-builds).

For `--target native` executables and Web packages built with `--export`, the
output's parent directory must already exist and be a real directory, not a
symbolic link or Windows junction. Otherwise the build fails with `SPX-I301`,
which names the parent and, for a link, suggests the resolved output path; a
missing parent gets a hint to create it first. Control characters in those
paths are shown escaped. Only the immediate parent is checked: on macOS,
`--target native -o /tmp/app` fails because `/tmp` links to `/private/tmp`, so
use `-o /private/tmp/app`. `--target native-callable` and Web packages built
without `--export` or `--profile` do not reject a linked parent:
`native-callable` builds into the directory the link resolves to, and a
missing or non-directory parent fails with `SPX-I107`. Such a Web package is
created through the link, and a missing or non-directory parent fails with
`SPX-I301` without a hint.

For command-profile projects, `run` executes the ordinary project entry, not
the process-input command function. The output points to the built adapters
that exercise that function.

Declare and stage dependencies without any implicit network access:

```sh
semaprax add . examples.meaning ^1.0.0 --external
semaprax fetch cache vendor/examples.meaning-1.0.0.subject.json
semaprax resolve . --target native64 --cache cache --write
```

`add` updates the manifest's dependency table; it refuses a name or range that
`check` could not resolve unless `--external` declares an ordinary package.
`fetch` verifies each named
Subject-v3 envelope and files it by digest. `resolve` selects only from that
explicit cache; none of these commands discovers a registry. See
[Unified CLI v1](UNIFIED-CLI-V1.md) for exact inputs and refusal codes.

## Diagnose command-line errors

Argument errors exit before compilation. Start with the command's help:

```sh
semaprax fmt --help
semaprax context --help
```

An unambiguous typo may suggest a command, such as
``unknown command `chek`; did you mean `check`?``. The standalone binary does
not suggest private commands. For a known command with bad arguments, follow
the scoped-help hint in its diagnostic.

Compiler errors have `SPX-...` codes. Use those codes in tests and tools,
not whole English messages. Human output includes `path:line:column` where
available; use `--json` for automation. SEMAPRAX is beta software, so check release
notes before assuming a cross-release diagnostic or ABI guarantee.

## Source checkout binaries

Install both source-checkout binaries with the locked dependency graph:

```sh
cargo install --locked --path .
cargo install --locked --path crates/semaprax-toolchain
```

The first command installs standalone `semaprax`; the second installs
unpublished `semaprax-full`. A release archive names its full CLI `semaprax`.

For a complete first project, continue with the executable
[quickstart](QUICKSTART.md). The exact capability boundary and byte-level help
contract are defined by [Capability-Aware CLI Help v1](CLI-HELP-V1.md), with
bounded typo guidance added by [v2](CLI-HELP-V2.md), known-command recovery
added by [v3](CLI-HELP-V3.md), and the guided overview plus `help all` added by
[v4](CLI-HELP-V4.md).
Human diagnostic rendering is defined by
[Human Diagnostic Locations v1](HUMAN-DIAGNOSTICS-V1.md).
