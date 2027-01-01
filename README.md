<div align="center">

# Semaprax

## An AI-native programming language for LLMs and AI coding agents

[Semaprax](https://wavect.io/semaprax/) is an open-source systems programming
language developed by Wavect GmbH. You keep readable `.spx` source files in Git.
Coding agents use a compiler-generated semantic program graph to trace callers,
inspect contracts, and propose changes tied to the exact revision they read.

### Meaning in. Verified machine code out.

[![CI](https://github.com/wavect/semaprax/actions/workflows/ci.yml/badge.svg)](https://github.com/wavect/semaprax/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/wavect/semaprax?label=release&color=7c3aed)](https://github.com/wavect/semaprax/releases/latest)
[![Status](https://img.shields.io/badge/status-beta-f59e0b.svg)](#project-status)
[![License](https://img.shields.io/badge/license-Apache--2.0-2563eb.svg)](LICENSE)

[**Install**](https://github.com/wavect/semaprax/releases/latest) · [Get started](#get-started) ·
[Why Semaprax?](#why-semaprax) ·
[Build agents](#agents-as-programs-not-just-prompts) ·
[Handbook](handbook/README.md) · [Examples](examples/README.md) · [Spec library](docs/index.md)

<a href="https://www.youtube.com/watch?v=1qgr4p0II5k"><img width="640" alt="Watch the Semaprax introduction on YouTube" src="https://github.com/user-attachments/assets/cc2143c3-4402-42ef-9952-b1c2fcc0b8ba" /></a>

[Take the two-minute visual tour](handbook/getting-started/see-it-in-action.md)

</div>

**Working from source?** [Follow one edit through the compiler](handbook/getting-started/source-tour.md).
See how to preview formatting, find one error among 33 and tell whether a
shorter proof report still answers your question.

**Building an app?** [Choose a Web, Rust or mobile example](examples/README.md#build-an-app-from-this-checkout).
Use the compiler and examples from the same checkout. The source tour
above pins an earlier revision.

## Why Semaprax?

Suppose two modules both define a function called `add`. You want an agent
to rename just one of them. How can you tell which calls will change?

In [the example below](#a-small-semaprax-program), `@id("math.add")` gives
one function a stable identity. The [rename preview](#preview-a-rename)
shows that only the declaration of `add` and the call in `main` would change.
If the program revision changes, Semaprax rejects the stale patch and
leaves your files untouched.

| What you get | Why it matters |
| --- | --- |
| **Stable identities** | A function keeps its explicit `@id` when you rename it, so tools can still find it. |
| **Context for large language models (LLMs)** | Choose a declaration and limit how many dependency levels, nodes, and bytes the compiler returns. |
| **Contracts, effects, and ownership** | Express what code expects, what it promises, which effects it declares, and how it owns or borrows values. |
| **Checked changes** | Inspect the impact of a proposed semantic edit before authorizing it. |
| **Typed runtime agents** | Separate an AI model's proposal from deterministic authorization, effect execution, and state transitions. |
| **Native code and WebAssembly** | Run ordinary programs with the interpreter or [compile supported programs](#build-something-your-existing-stack-can-call) for a specific target. |

You can write, check, and run ordinary Semaprax programs without an AI model or API key.

[![Recorded Semaprax CLI walkthrough: check a program, run it, inspect its meaning, and test a project](handbook/assets/demo/first-steps.gif)](handbook/getting-started/see-it-in-action.md)

## Get started

### Install a published release and run your first project

macOS (Apple Silicon or Intel) and GNU/Linux (x86-64 or ARM64):

```sh
curl -fsSL https://github.com/wavect/semaprax/releases/latest/download/install.sh | sh
```

Windows x64, in PowerShell:

```powershell
irm https://github.com/wavect/semaprax/releases/latest/download/install.ps1 | iex
```

The installer needs no administrator rights. It checks the archive against the
release's `SHA256SUMS`, and checks the publisher's attestation only when the
GitHub CLI is installed. To read the script first, pin a version, change the
location or uninstall, see the
[install guide](handbook/getting-started/install.md#one-command-installation).
Open a new terminal afterward, in a directory where `first-semaprax` does not
yet exist. This example needs no Git, Rust, Clang, Node.js, or model provider.

```sh
semaprax --version
semaprax new first-semaprax
semaprax check first-semaprax/semaprax.toml
semaprax test first-semaprax/semaprax.toml
semaprax run first-semaprax/semaprax.toml
```

The generated calculator prints **`42`**. It includes a manifest, source, tests,
and an `AGENTS.md` with project commands and language-specific guidance.
`new` requires a fresh destination; it does not initialize Git, install
packages, or access the network. The
[full quickstart](handbook/getting-started/first-project.md) takes the project
further.

### Install by hand

Open the [latest GitHub release](https://github.com/wavect/semaprax/releases/latest),
download the archive for your computer and `SHA256SUMS` from **the same
release**, verify the archive, extract it and add the directory containing
`semaprax` to your `PATH`. The
[install guide](handbook/getting-started/install.md#macos-and-linux) gives the
commands for each step, including the checksum and attestation checks.

### Build from source (development snapshot)

Source builds need **Git and Rust/Cargo 1.88+**. The two commands below use the
checker and interpreter; they do not require Clang, Node.js, or a model
provider. Cargo may download Rust dependencies and compile the toolchain on the
first run. The checkout below reproduces the source used in this guide.

```sh
git clone https://github.com/wavect/semaprax.git
cd semaprax
git switch --detach f76d70a561c95028a336f20f7c83df85c88710b2

cargo run --locked -p semaprax -- check examples/meaning.spx
cargo run --locked -p semaprax -- run examples/meaning.spx
```

The first command reports a verified program and its revision. The second
prints **`42`**. No global installation or `PATH` change is needed.

To get the short `semaprax` command from the checkout:

```sh
cargo install --locked --path . --bin semaprax
export PATH="$HOME/.cargo/bin:$PATH"
semaprax --version
```

That installs only the standalone `semaprax`; without `--bin`, Cargo also
installs `semapraxd`. A release archive's `semaprax` is the full build
(`semaprax-full` in source), so a few commands differ; the
[install guide](handbook/getting-started/install.md#install-from-source)
lists exactly which binary each command installs. With a source-installed CLI
the commands below run from the repository root, and to stay
with the no-install route you can replace `semaprax` with
`cargo run --locked -p semaprax --`.

## A small SEMAPRAX program

This is the complete [example program](examples/meaning.spx) that the source
route above checks and runs. Most commands from here on use the repository's
`examples/` directory, so they assume a source checkout.
The program:

```semaprax
module examples.meaning;

@id("math.add")
fn add(left: i64, right: i64) -> i64
    requires left >= 0
    requires right >= 0
    ensures result == left + right
{
    left + right
}

@id("app.main")
fn main() -> i64
    ensures result == 42
{
    add(19, 23)
}
```

`add` is the human-facing name; `math.add` is its persistent semantic identity.
`requires` and `ensures` are part of the function's meaning, not just comments.
The last expression is the function's result.

Verification is progressive: the implemented checks and contract machinery
combine static validation with runtime guards in supported profiles.
**“Verified” does not mean every program has a full formal proof or is bug-free.**
The [handbook](handbook/README.md) is the friendly path from first program to
project. The [language tour](docs/LANGUAGE-TOUR.md) covers the rules through
committed, compiler-checked examples.

## For AI coding agents: inspect meaning, then change it

[Set up Codex or Claude Code in a project](docs/AGENT-PROJECT-SETUP.md)
with one local command. It checks the compiler version and locates a declaration
before installing the project skill.

Start with the same program, but ask for the representation a tool can use:

```sh
# The complete semantic graph for this file.
semaprax graph examples/meaning.spx

# Bounded context around one stable declaration identity.
semaprax context examples/meaning.spx app.main \
  --depth 1 --max-bytes 65536 --max-nodes 256

# Just the contract-oriented view of the function it calls.
semaprax context examples/meaning.spx math.add --depth 1 --filters contracts
```

### Preview a rename

The [sample patch](examples/rename.spatch) renames `add` to `checked_add`.
Run `semaprax check examples/meaning.spx` and copy the full revision,
including the `sha256:` prefix. Save a copy of the patch as `rename.spatch`
in the repository root and replace `GRAPH_REVISION` with that revision.

```sh
semaprax impact examples/meaning.spx rename.spatch
```

The [impact report](docs/SEMANTIC-IMPACT-V1.md) lists `math.add` and
`app.main` under `source_consumers`. The command leaves the source unchanged.
To see why the revision matters, temporarily change `add(19, 23)` to
`add(20, 22)` in the example and repeat the preview. Both calls return
`42`, but the second preview stops with `SPX-G409` because the patch
refers to the earlier revision. Restore the original call when you're done.

[Semantic patches](docs/SEMANTIC-PATCH-V2.md) and the
[managed workspace protocols](docs/DEVELOPMENT.md) implement defined editing
operations, not arbitrary AI rewrites. Supported patches check their base
revision and semantic constraints before changing source. Read-only reports
are not permission to write, and multi-file validation is not itself publication.

For tool builders, the repository includes MCP-connected review/publication
workflows in [the agent-workflow package](packages/semaprax-agent-workflow/README.md)
and a [Rust embedding API](examples/embedding-api/README.md). These are scoped
integration routes, not a universal IDE agent or an unrestricted filesystem API.

### Give your coding agent the language, not a guess

Every generated project includes `AGENTS.md`. The installed compiler also
carries targeted language help, declaration examples, and diagnostic fixes:

```sh
semaprax help language
semaprax help language topics
semaprax help diagnostic SPX-T208
semaprax help diagnostic codes
```

Use the [agent quick reference](docs/AGENT-QUICK-REFERENCE.md),
[standard library catalog](docs/STANDARD-LIBRARY-CATALOG.md), and
[language shapes catalog](docs/LANGUAGE-SHAPES-CATALOG.md) as compact context.
The [VS Code extension](editors/vscode/README.md) adds `.spx` highlighting.
Other editors can start [`semaprax lsp`](docs/LANGUAGE-SERVER-V1.md).
MCP clients can start [`semaprax mcp`](docs/PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md#register-the-server).

## Agents as programs, not just prompts

**A model can propose an action. That does not give it authority to perform it.**

Semaprax also has source-defined Agents with typed roles for tasks, state,
observations, proposals, outcomes, and results. Its implemented iterative
lifecycle separates model output from the deterministic code that decides what
happens next:

```text
Initialize once
    ↓
Observe → model proposes → decode typed Proposal → authorize → execute → reduce
    ↑                                                                      │
    └──────────────────────────── Continue ────────────────────────────────┘
                                      or Complete / Suspend / Fail
```

The [iterative lifecycle](docs/AGENT-ITERATIVE-LIFECYCLE-V2.md),
[typed effects](docs/AGENT-TYPED-EFFECTS-V3.md), and
[Direct Runtime](docs/AGENT-RUNTIME-V2.md) give this separation executable form.
The checked reducer chooses the next state; authorization runs again for each
turn; host capabilities and handlers are supplied explicitly.

<details>
<summary><strong>Explore streaming, budgets, recovery, and migration</strong></summary>

| Capability | Current implementation boundary |
| --- | --- |
| **Typed proposals and streaming validation** | Compiler-derived Proposal schemas constrain decoding. The bound source-model route rejects malformed or mismatched proposals before typed-effect dispatch. |
| **Budgets and deadlines** | Execution and model-policy routes apply their configured limits to iterations, work, calls, bytes, tokens, and quoted costs. Accounting distinguishes reservations, observations, and unknown usage. |
| **Checkpoints and recovery** | Separate durable profiles journal intent before dispatch and retain outcomes. An unresolved attempt is uncertainty, not permission to try again. |
| **Retries and failover** | The generic host-integration profile supports bounded retries and ordered failover, including a durable profile bound to retained execution and model policy. The bound source-model route does **not** yet admit automatic retries or provider switching. |
| **State migration** | Checked migration profiles move admitted state between explicitly bound revisions while retaining their authorization and cumulative-accounting requirements. |

These are advanced, evolving runtime integrations. Provider adapters,
credentials, persistence, and actual external authority belong to explicit host
implementations. Source Agent stages currently use the retained interpreter;
this is not a claim of native/Wasm Agent-stage parity, guaranteed provider
billing, or a turnkey hosted agent service.

Start with [Source Model Operation](docs/SOURCE-MODEL-OPERATION-V1.md),
[model budget policy](docs/MODEL-BUDGET-POLICY-V1.md), and
[the live invocation contract](docs/LIVE-INVOCATION-CONTRACT-V1.md).

</details>

Source Agent execution currently uses the retained interpreter and explicitly
supplied host integrations. Start with the linked lifecycle and runtime guides;
this is not a one-command hosted agent service.

## A real language beneath the agent tooling

The development tree goes beyond a calculator. Its supported language profiles
include the following; individual constructs and target combinations still have
explicit limits.

| Area | Explore |
| --- | --- |
| **Data modeling** | Records, variants, `Option`, `Result`, matching, classes, and inheritance. |
| **Control flow** | Expression-valued blocks and conditionals, immutable bindings, explicit mutation, and loops. |
| **Ownership and cleanup** | Owned values, borrowed views, resources, and checked cleanup in the supported ownership profiles. |
| **Generic programming** | Generic functions, records and variants, compiler collections, iterators, function values, and bounded closure profiles. |
| **Useful data and I/O** | Text, Unicode operations, bytes, parsing, and bounded filesystem, process, and network integrations. |
| **Projects** | Multi-file manifests, declared tests and exports, and explicitly supplied dependency inputs. |

Follow the [handbook](handbook/README.md), then choose a runnable
[example](examples/README.md). The [completion matrix](docs/COMPLETION-MATRIX.md)
separates these implemented profiles from the broader language goal.

<details>
<summary><strong>Further experiments: application services and economic agents</strong></summary>

The [development changelog](CHANGELOG.md) also tracks checked-source HTTPS,
explicit Rust-host authentication/session composition, and checkpointed job
execution. These are individual language or host-integration profiles, not a
complete web application framework.

The [economic-agent implementation](src/economic_agent.rs) explores policy-bound
payment intents, simulation, approval, signing/broadcast boundaries, and
reconciliation. The host supplies the wallet, signing, transport, and journal
implementations. Model output is not payment authority; there is no built-in
wallet, mainnet authority, or exactly-once payment guarantee.

</details>

## Build something your existing stack can call

You do not need to replace an entire application to explore Semaprax. Start
with a small computational kernel, validator, or parser and keep the UI,
networking infrastructure, and application services in your host stack.

### From Semaprax to JavaScript through WebAssembly

With **Node.js 22+**, run this from the repository root. The build emits a Wasm
module plus JavaScript bindings and TypeScript declarations:

```sh
semaprax build examples/calculator.spx --target web \
  --export calculator.add --export calculator.subtract \
  --export calculator.multiply --export calculator.divide \
  --export calculator.is-negative --export calculator.not \
  -o target/calculator-web

node scripts/verify-wasm-scalar-exports.mjs target/calculator-web
```

The verifier prints **`scalar-exports-v1-ok`**. Now call the generated package:

```sh
node --input-type=module <<'JS'
import { readFile } from 'node:fs/promises';
import { instantiateBytes } from './target/calculator-web/semaprax.bindings.js';

const runtime = await instantiateBytes(await readFile('target/calculator-web/app.wasm'));
console.log(runtime.call('calculator.add', 19n, 23n));
// { ok: true, value: 42n }
JS
```

The API uses the stable identity `calculator.add`, not a generated display
name. Semaprax's `i64` values cross this JavaScript boundary as `BigInt`, hence
`19n` and `23n`. Contract and arithmetic failures use structured status results.
See [scalar exports](docs/WASM-SCALAR-EXPORTS-V1.md) and the
[browser example](examples/calculator-web/README.md).

### Build a browser app and its server from one module

The [Workboard preview](examples/webapp/README.md) uses SEMAPRAX for its
record definitions, sign-in rules, typed cards and actions. With the compiler
from this branch and Node.js 22 or later, generate and start it locally.

```sh
WORKBOARD="$(mktemp -d)"
semaprax webapp examples/webapp/workboard.spx -o "$WORKBOARD/app"
node "$WORKBOARD/app/server.mjs" --host 127.0.0.1 --port 0 --data "$WORKBOARD/data" --setup
```

Open the printed numeric URL exactly as shown. Keep the
[loopback setup port](docs/WEBAPP-PROJECTION-V3.md#loopback-setup) private.
Anyone who can reach it has full access until the first password is saved.
Create an active member with a password and leave **viewer** off.
Sign in and create a task. **Complete** runs the checked operation on the
server. Edit [workboard.spx](examples/webapp/workboard.spx) to change the
generated application. The [view guide](docs/WEBAPP-VIEWS-V1.md) explains
the available components and the limits of this local profile.

### Call Rust from SEMAPRAX and SEMAPRAX from Rust

[The SEMAPRAX export](examples/calculator-rust/functions/math.spx) calls
`adjust(twice(value))`. The two Rust implementations use ordinary functions.
To see the Rust signatures and required host capabilities before building
the native package, run

```sh
semaprax-native-rust-sdk preview --stdin --export calculator.apply \
  --import host.double --import host.adjust --capability host.math \
  < examples/calculator-rust/functions/math.spx
```

[Build the local Cargo package](examples/calculator-rust/README.md#use-ordinary-functions-for-mixed-imports)
with the same selection. The host supplies the exact capability set at
construction. A Rust function returning a standard boxed error can use `?`
on both construction and execution.

```rust
let mut sdk = NativeRustSdk::new(Functions { double, adjust }, &["host.math"])?;
assert_eq!(sdk.apply(20)?, 42);
```

The [complete consumer](examples/calculator-rust/functions/main.rs) shows
how a fallible import returns a `Result` and how a callback borrows local
state. Only the admitted scalar signatures cross this bridge. Native host
functions run with the authority of the host process. Review them as trusted
code before linking.

### Other targets and integrations

The native path emits C11 and uses **Clang**. Selected generated Rust SDKs and
owned-data JavaScript/Rust interfaces are also available as developer previews.
Some require the separate `semaprax-full` toolchain rather than the standalone
CLI; follow the [Rust consumer](examples/calculator-rust/README.md) or
[owned-data API](docs/PUBLIC-OWNED-DATA-API-V1.md) instructions for that route.
Generated preview packages are not a promise of registry publication, a stable
ABI, or support for every language feature on every target.

## What should you build first?

| Start with | Why it is a useful first experiment |
| --- | --- |
| [Request tracker](examples/request-web/README.md#run-the-full-stack-tracker) | Generate the UI and local server from one module. Try finishing an old ticket after you start a new one. |
| [Inline Rust](crates/semaprax-inline/README.md#write-functions-directly-in-rust) | Define a checked function inside `semaprax!` and call it from Rust with `?`. |
| [Android and iOS](examples/mobile-bindings/README.md#build-the-demo-apps) | Run the same request logic behind two native interfaces. |
| [Calculator project](examples/calculator-project/semaprax.toml) | Learn multi-file imports, tests, and browser exports without external services. |
| [Configuration validator](examples/config-validator-project/semaprax.toml) | Explore a small text-processing kernel with explicit input boundaries. |
| [Binary frame parser](examples/binary-frame-project/semaprax.toml) | Work with indexed bytes, validation, and checksums. |
| [Text analytics](examples/text_analytics.spx) | Try strings, borrowed views, byte traversal, and ordinary computation. |

For an agent-tooling experiment, inspect `math.add` with `context` and follow
[semantic impact](docs/SEMANTIC-IMPACT-V1.md) into a supported rename on a copy.
The committed `examples/rename.spatch` deliberately contains a revision
placeholder; obtain the current revision before using it, and do not mutate
the canonical example used by repository tests.

## The programming model

```mermaid
flowchart LR
    S["Readable .spx source in Git"] --> H["Checked compiler representation"]
    H --> G["Versioned semantic graph"]
    G --> Q["Context, queries, impact and review"]
    G --> T["Replay-checked semantic edits"]
    T --> S
    H --> I["Interpreter"]
    H --> N["Native via C11 / Clang"]
    H --> W["Core WebAssembly / JS bindings"]
```

These paths share checked program meaning, but admit different subsets.
The graph describes the program; it does not itself grant write, network,
build, payment, or publication authority.

## Project status

Semaprax is in **beta**. The toolchain is for evaluation and development.
The [completion matrix](docs/COMPLETION-MATRIX.md) rates the full product
goal as **Partial** and lists the checks and limits for each feature.

- **Published binaries** are listed on the [latest release page](https://github.com/wavect/semaprax/releases/latest)
  with their version, platform requirements, and checksums.
- **This checkout** declares [version 0.16.0](Cargo.toml). The `main` branch
  can include changes that have yet to ship in a release.

General ownership and lifetime support, a stable public ABI, and broader
package and target support are still in development.

The long-term ambition is a systems language in which agents manipulate meaning,
humans retain readable source and review control, and compilation connects both
to native and portable execution. Memory safety without a mandatory tracing
collector, richer verification, broader interoperability, and better agent
workflows belong to that [language contract](docs/RFC-0001.md).

Bounded context can help an agent focus on a change. Token use, cost, and
accuracy depend on the task. See the [roadmap](docs/ROADMAP.md) for planned
work and the [changelog](CHANGELOG.md) for release history.

## Documentation

| Your next question | Start here |
| --- | --- |
| What does Semaprax look like in use? | [Visual tour](handbook/getting-started/see-it-in-action.md) · [Examples](examples/README.md) |
| How do I install it and run a project? | [Install](handbook/getting-started/install.md) · [First project](handbook/getting-started/first-project.md) |
| How do I write the language? | [Handbook](handbook/README.md) · [First program](handbook/getting-started/first-program.md) |
| What should my coding agent read? | [Agent quick reference](docs/AGENT-QUICK-REFERENCE.md) · [Library catalog](docs/STANDARD-LIBRARY-CATALOG.md) |
| How do I use the tools? | [CLI guide](docs/CLI-GUIDE.md) · [VS Code extension](editors/vscode/README.md) |
| How do typed runtime agents work? | [Iterative lifecycle](docs/AGENT-ITERATIVE-LIFECYCLE-V2.md) · [Direct Runtime](docs/AGENT-RUNTIME-V2.md) |
| Where are the exact protocols and audit references? | [Specification library](docs/index.md) · [Reference contents](docs/SUMMARY.md) |

Versioned specifications define precise behavior for integrations; they are
reference material, not prerequisites for your first program.

## CLI overview

<details>
<summary>Everyday commands at a glance</summary>

| Command | Purpose |
| --- | --- |
| `semaprax new <destination>` | Create the built-in starter project in a fresh directory. |
| `semaprax check <input>` | Check a source file or project. |
| `semaprax package search` / `semaprax package install` | [Find a pinned source package and create a locked project for offline builds](docs/PACKAGE-SOURCE-CATALOG-V1.md). |
| `semaprax run <input>` / `semaprax test <project>` | Run a program or its declared project tests. |
| `semaprax fmt <file> --check` | Check canonical formatting without rewriting the file. |
| `semaprax graph <input>` | Inspect the semantic graph. |
| `semaprax context <input> <id> …` | Retrieve bounded context around a declaration. |
| `semaprax impact` / `semaprax review` | Inspect supported proposed changes. |
| `semaprax patch` | Apply a supported single-file semantic transaction. |
| `semaprax build <input> --target …` | Build an artifact admitted by the selected target/profile. |
| `semaprax help language` / `semaprax help diagnostic <code>` | Retrieve installed language guidance or an indexed diagnostic fix. |

Run `semaprax --help` for the guided overview, `semaprax <command> --help`
for exact arguments, and `semaprax help all` for the complete command list.

</details>

## Contributing

**Try a small program. Find the boundary. Help make it better.**

Useful contributions include runnable examples, clearer diagnostics,
reproducible bug reports, adversarial tests, target parity, and measured
agent-workflow experiments. Start with [First contribution](docs/FIRST-CONTRIBUTION.md),
[CONTRIBUTING.md](CONTRIBUTING.md), and [AGENTS.md](AGENTS.md).
Changes to syntax, graphs, effects, ownership, contracts, or ABIs should begin
with an RFC or an explicit update to an existing one.

On Unix, the complete repository gate is:

```sh
scripts/quality.sh full
```

[Report an issue](https://github.com/wavect/semaprax/issues) ·
[Discuss an idea](https://github.com/wavect/semaprax/discussions) ·
**Star the repository to follow the work.**

## Citation and license

Created and maintained by **Wavect GmbH**. Licensed under
[Apache 2.0](LICENSE). For research citations and claim-specific evidence,
see [CITATION.cff](CITATION.cff) and [CITATION.md](CITATION.md).
