# Installed Agent Guidance v1

Status: implemented authority-free installed projection; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
The earlier five-case local witness retains its original execution scope.

Audience: compiler contributors, coding agents, CLI users, and reviewers of
version-matched installed guidance.

The `semaprax` binary includes a closed set of compiler-version-matched guides
for language, graph, standard library, packages, effects, and workflows. Agents
need neither a checkout nor a network service to read them. The set also lists
Universal Semantic Query v1's exact eight operations and Universal Semantic
Transaction v1's closed four-operation algebra.

These documents are data. They are not compiler input, executable
instructions, binary attestation, live service discovery, or a capability
grant.

The separate [Installed Diagnostics v1](INSTALLED-DIAGNOSTICS-V1.md) projection
catalogues version-matched static diagnostic identifiers and explains one
installed code. Guidance does not duplicate or imply that catalogue.

## Public API and selectors

`src/installed_guidance.rs` owns the library projection and exports:

```rust
pub enum InstalledSkill {
    Agent,
    Language,
    Graph,
    Stdlib,
    Packages,
    Effects,
}

pub const INSTALLED_SKILL_SCHEMA: &str = "semaprax.installed-skill.v1";
pub const INSTALLED_QUERY_CAPABILITIES_SCHEMA: &str =
    "semaprax.installed-query-capabilities.v1";
pub const MAX_INSTALLED_GUIDANCE_BYTES: usize = 1_048_576;

pub fn installed_skill(skill: InstalledSkill) -> Result<InstalledGuidance, _>;
pub fn installed_query_capabilities() -> Result<InstalledGuidance, _>;
```

`InstalledSkill::ALL`, `as_str`, and `parse` define the exact lowercase closed
selector inventory: `agent`, `language`, `graph`, `stdlib`, `packages`, and
`effects`. An `InstalledGuidance` exposes only its schema, digest, and exact
canonical JSON.

The CLI adapters are:

```text
semaprax skills get <agent|language|graph|stdlib|packages|effects>
semaprax skills get language --text
semaprax skills install [<dir>]
semaprax query --capabilities
```

`skills install` writes the short language skill into an existing project
(`.` when no directory is given):

- `.claude/skills/semaprax/SKILL.md` is created with the skill between the
  lines `<!-- semaprax:skills:start -->` and `<!-- semaprax:skills:end -->`.
- `AGENTS.md` gets a short section between the same two lines. A guide the
  project already has keeps its text; the section is added at its end.

A later run replaces only the text between the markers and prints one line for
each file: `created`, `updated` or `unchanged`. It refuses, with status 1 and
before writing anything, a skill file without the markers, markers that are
missing, repeated or reversed, a link, and text that is not UTF-8.
Each file is written beside its target and renamed over it. A target that
changed after it was read is refused and left as it is. The refusals are plain
messages, like the other `skills` usage errors.

`--text` is admitted for `language` alone and prints the short Markdown skill
[`skills/semaprax/SKILL.md`](../skills/semaprax/SKILL.md) instead of the JSON
envelope. That file and [`llms.txt`](../llms.txt) (copied to
[`handbook/llms.txt`](../handbook/llms.txt) for the documentation site) are
generated from `help language` output; `tests/documentation.rs` fails when they
drift and compiles the skill's examples. Regenerate them with
`cargo test --locked -p semaprax --test documentation -- --ignored
regenerate_agent_entry_files`.

Each successful CLI command writes the exact bytes returned by the
corresponding library constructor. The grammar accepts no skill aliases,
wildcards, host-selected paths, response files, or extra operands. Invalid or
unknown grammar exits with status 2 before constructing an artifact.

## Canonical envelope and identity

Both artifact kinds use the exact compact, recursively key-sorted outer
envelope below, terminated by one LF:

```json
{"digest":"sha256:...","payload":{},"schema":"..."}
```

`digest` binds the exact canonical payload bytes, including their terminal LF,
as lowercase SHA-256 over:

```text
domain || u64le(payload_byte_length) || payload_bytes
```

The domains are:

```text
semaprax.installed-skill.payload.digest.v1\0
semaprax.installed-query-capabilities.payload.digest.v1\0
```

Every complete envelope is at most 1,048,576 bytes. `SPX-G534` reports invalid
embedded material or build identity; `SPX-G535` reports a document that exceeds
the capacity limit.

Every payload carries `authority: false` and a compiler binding containing the
Cargo package name and version, an optional build commit, and
`binary_identity_claimed: false`. When present, the build commit is exactly 40
lowercase hexadecimal characters. This metadata identifies the installed
package build inputs available to the compiler; it is not a reproducible-build
claim, executable hash, signature, or provenance attestation.

## Six installed skills

All skill payloads contain `authority`, `compiler`, `content`, `limits`,
`nonclaims`, `skill`, and `sources`.

- `agent` embeds the agent quick reference, names the installed semantic query
  and transaction schemas, and reports exact operation field inventories for
  rename, whole-block replacement, contract addition, and declaration addition.
- `language` embeds the agent quick reference and declaration-shapes catalog.
  The example-derived shapes are not a complete formal grammar.
- `graph` embeds the declaration-shapes catalog and lists the current Project
  semantic projection schemas, all seven universal query payload schemas, the
  retained-index and service-history query schemas, and the corresponding
  narrow read-operation inventory. It does not promise a complete or stable
  module graph schema or node/edge catalog.
- `stdlib` embeds the generated standard-library guide and parses the installed
  standard-library catalog into canonical JSON. Catalog status and target rows
  remain descriptive rather than release promotion.
- `packages` parses the installed standard-library package catalog and states
  that ordinary dependency material is an explicit caller-supplied,
  authenticated subject closure. It supplies no registry, network fetch,
  installed ordinary-package inventory, or project admission claim.
- `effects` derives the sorted unique compiler-owned host-operation effects and
  standard-library-declared effect tokens from installed compiler constants and
  the embedded catalog. It is not a complete stable vocabulary for
  user-defined effects or capabilities.

Each `sources` row binds the exact embedded source bytes with byte length,
format, stable resource ID, optional source schema, and a digest using:

```text
semaprax.installed-guidance.source.digest.v1\0
    || u64le(source_byte_length) || source_bytes
```

This source identity makes the provenance of copied content reviewable without
granting a caller access to repository paths or trusting separately installed
documentation at runtime.

## Installed query capabilities

`semaprax.installed-query-capabilities.v1` reports exactly these Universal
Semantic Query v1 operations, in order:

```text
declarations
symbol
context
impact
available_operations
ownership_at_expression
declaration_consumers
next_constructs
```

Each row names the owning result payload schema. The document also carries the
query request/result schemas, declaration/consumer paging bounds, and exact
field inventories for the four installed transaction operations.
`host_grants` is the empty array and `authority` is false.

This is installed-support metadata, not live workspace, service, transport,
plugin, or host discovery. It cannot enable an operation or change request
capabilities. `available_operations` still requires an exact workspace
revision and declaration target, and an available rename does not prove that
an arbitrary proposed name will validate.

## Authority and compatibility

Constructing either artifact reads only resources already embedded in the
binary. It does not inspect the current directory, home directory, repository,
environment-selected resource paths, installed packages, service state, or the
network. It performs no filesystem write, process execution, source mutation,
cache update, transaction, build, test, commit, signing, deployment, payment,
or publication action.

The feature is additive. It does not change `.spx` parsing or formatting,
legacy declaration query behavior, Project or managed Workspace revisions,
Semantic Workspace Image, canonical workspace revision, query, transaction,
service, or frozen Project Agent Transport v5 bytes. It adds no MCP, LSP,
editor, daemon, wire discovery, generated SDK, installation/update mechanism,
or general skill execution protocol.

## Focused evidence

The integration evidence lives in
`tests/projections/installed_guidance.rs` as a module of the existing
projections harness. It covers exact core/CLI parity for all six selectors;
deterministic canonical LF-terminated envelopes, payload/source digests,
compiler version binding, and the one-MiB bound; inert unknown and malformed
grammar from an empty working directory; the exact authority-free seven-query
and four-transaction operation inventories; and byte-exact preservation of the legacy source-query
route.

The focused gate is:

```sh
CARGO_TARGET_DIR=target/installed-agent-guidance-v1 \
  cargo test --locked -p semaprax --test projections \
  installed_guidance --no-fail-fast
```

That command passes 5/5 in this checkout. The focused library constructors pass
4/4 unit cases, and the two new CLI parsers each pass their focused unit case.
